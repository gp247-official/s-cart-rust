//! `gp247:doctor`, `gp247:info` and `gp247:admin-password`.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-004
// @aidlc-story US-CLI-doctor-registered-checks
// @aidlc-story US-CLI-doctor-cache-store
// @aidlc-story US-CLI-admin-password-reset
// @aidlc-story US-security-headers-doctor-checks
// @aidlc-adr ADR-system-cli-command-naming
// @aidlc-adr ADR-system-cli-command-output-envelope

use laravel::console::{Console, command};
use laravel::container::Inject;
use serde_json::{Value, json};

use crate::admin_shell::infrastructure::models::AdminUser;
use crate::security_headers::infrastructure::checks::live_headers_row;
use crate::system_cli::application::admin_password::{
    Lookup, find_administrator, generate_password, policy_problems, reset_password,
};
use crate::system_cli::application::confirmation::{Gate, confirm_or_refuse};
use crate::system_cli::application::doctor::run_doctor;
use crate::system_cli::application::envelope::ErrorCode;
use crate::system_cli::application::health_checks::HealthChecks;
use crate::system_cli::application::info::collect_info;
use crate::system_cli::application::password_input::{PasswordInput, read_password};
use crate::system_cli::application::precondition::Precondition;
use crate::system_cli::application::report::{CommandReport, OutputFormat, print_always, run_reported};
use crate::system_cli::domain::health::DoctorReport;

/// `gp247:doctor` failed: at least one environment check fails.
///
/// AI-DLC: unit system-cli · story US-CLI-001
pub const CHECKS_FAILED: ErrorCode = ErrorCode::new("checks_failed");
/// No administrator has that login name.
///
/// AI-DLC: unit system-cli · story US-CLI-001
pub const USER_NOT_FOUND: ErrorCode = ErrorCode::new("user_not_found");
/// The typed password breaks the administrators' policy, or its two entries differ.
///
/// AI-DLC: unit system-cli · story US-CLI-001
pub const INVALID_PASSWORD: ErrorCode = ErrorCode::new("invalid_password");
/// First prompt of `gp247:admin-password --password-stdin` on a terminal.
pub const NEW_PASSWORD_PROMPT: &str = "New password";
/// Confirmation prompt of `gp247:admin-password --password-stdin` on a terminal.
pub const NEW_PASSWORD_AGAIN_PROMPT: &str = "Type the new password again";
/// Question of the confirmation gate of `gp247:admin-password`.
pub const RESET_QUESTION: &str = "Reset the password now?";

/// Check that this server can run S-Cart: binary, storage, database, install state and registered checks.
#[command("gp247:doctor")]
pub async fn doctor(
    #[command(flatten)] format: OutputFormat,
    /// Also ask the site address (APP_URL) and compare the headers visitors receive with the settings.
    #[arg(long)]
    probe_headers: bool,
    checks: Inject<HealthChecks>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:doctor", format);
    run_reported(console, &mut report, async |console, report| {
        let mut doctor = run_doctor(&checks).await;
        if probe_headers {
            doctor.push(live_headers_row().await);
        }
        let data = json!({ "checks": doctor.rows(), "summary": doctor.summary() });
        if !report.is_json() {
            print_doctor(console, &doctor);
        }
        Ok(if doctor.failed() {
            report.failure(
                console,
                CHECKS_FAILED,
                "Some checks fail; fix the lines marked `fail` before serving the site.",
                data,
            )
        } else {
            report.success(console, data, |console| console.success("No blocking problem found."))
        })
    })
    .await
}

/// Prints the doctor lines as a table.
fn print_doctor(console: &mut Console, doctor: &DoctorReport) {
    console.table(
        ["Check", "Status", "Detail"],
        doctor.rows().iter().map(|row| {
            let detail = if row.items.is_empty() {
                row.detail.clone()
            } else {
                format!("{}: {}", row.detail, row.items.join(", "))
            };
            [row.name.clone(), row.status.label().to_string(), detail]
        }),
    );
}

/// Show the GP247 crates in this binary, the drivers in use and whether the site is installed.
#[command("gp247:info")]
pub async fn info(#[command(flatten)] format: OutputFormat, console: &mut Console) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:info", format);
    run_reported(console, &mut report, async |console, report| {
        let info = collect_info().await;
        let data = serde_json::to_value(&info)?;
        Ok(report.success(console, data, |console| {
            let show = |value: &Option<String>| value.clone().unwrap_or_else(|| "-".into());
            let mut rows = vec![["app".to_string(), info.app.clone()]];
            rows.extend(
                info.versions
                    .iter()
                    .map(|(name, version)| [format!("gp247-{name}"), show(version)]),
            );
            rows.push(["installed".into(), show(&info.installed.map(|v| v.to_string()))]);
            rows.push([
                "pending migrations".into(),
                show(&info.pending_migrations.map(|v| v.to_string())),
            ]);
            rows.extend(
                info.drivers
                    .iter()
                    .map(|(name, driver)| [format!("{name} driver"), driver.clone()]),
            );
            console.table(["Item", "Value"], rows);
        }))
    })
    .await
}

/// Reset an administrator's password and sign the account out everywhere; generates one unless
/// `--password-stdin` is given.
#[command("gp247:admin-password")]
pub async fn admin_password(
    /// Login name of the administrator (any letter case).
    username: String,
    /// Read the new password from stdin (one line); on a terminal, ask for it twice without echo.
    #[arg(long)]
    password_stdin: bool,
    /// Do not ask for confirmation (required with --json or without a terminal).
    #[arg(long)]
    force: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:admin-password", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let user = match administrator(console, report, &username).await? {
            Ok(user) => user,
            Err(code) => return Ok(code),
        };
        let (password, generated) = if password_stdin {
            match typed_password(console, report).await? {
                Ok(password) => (password, false),
                Err(code) => return Ok(code),
            }
        } else {
            (generate_password().await?, true)
        };
        let consequences = format!(
            "This replaces the password of `{}` and signs the account out of every browser and remembered device.",
            user.username
        );
        if let Gate::Stop(code) = confirm_or_refuse(console, report, RESET_QUESTION, &consequences, force).await? {
            return Ok(code);
        }
        let locked = !user.is_active();
        let user = reset_password(user, &password).await?;
        if locked {
            report.warn(
                console,
                "The account is locked; it cannot sign in until it is unlocked on the Users screen.",
            );
        }
        let shown = generated.then(|| password.clone());
        let data = json!({ "username": user.username, "password": shown, "sessions_revoked": true });
        Ok(report.success(console, data, |console| {
            console.success(format!(
                "Password of `{}` reset; every session of the account was signed out.",
                user.username
            ));
            if generated {
                // WHY: shown only once; `--quiet` must not swallow it after the old password is gone.
                print_always(console, format!("Username: {}", user.username));
                print_always(console, format!("Password: {password}"));
                console.warn("The password is shown only once; store it now.");
            }
        }))
    })
    .await
}

/// The administrator named `username`, or the exit code after reporting `user_not_found` / an ambiguous name.
async fn administrator(
    console: &mut Console,
    report: &mut CommandReport,
    username: &str,
) -> laravel::Result<Result<AdminUser, u8>> {
    let username = username.trim();
    Ok(match find_administrator(username).await? {
        Lookup::Found(user) => Ok(*user),
        Lookup::Missing => {
            let message = format!("No administrator is named `{username}`.");
            Err(report.failure(console, USER_NOT_FOUND, &message, Value::Null))
        }
        Lookup::Ambiguous(names) => {
            let message = format!(
                "Several administrators match `{username}` in different letter case ({}); type the exact name.",
                names.join(", ")
            );
            let data = json!({ "errors": { "username": [message.clone()] } });
            Err(report.failure(console, ErrorCode::INVALID_INPUT, &message, data))
        }
    })
}

/// The password of `--password-stdin`, checked against the policy in force; `Err(exit code)` when the run
/// ended (missing, mismatch or policy failure — the password is never repeated).
async fn typed_password(console: &mut Console, report: &mut CommandReport) -> laravel::Result<Result<String, u8>> {
    let password = match read_password(console, NEW_PASSWORD_PROMPT, NEW_PASSWORD_AGAIN_PROMPT).await? {
        PasswordInput::Given(password) => password,
        PasswordInput::Missing => {
            return Ok(Err(report.failure(
                console,
                ErrorCode::PASSWORD_REQUIRED,
                "No password was given; type it at the prompt or pipe one line to --password-stdin.",
                Value::Null,
            )));
        }
        PasswordInput::Mismatch => {
            return Ok(Err(report.failure(
                console,
                INVALID_PASSWORD,
                "The two passwords differ.",
                Value::Null,
            )));
        }
    };
    let problems = policy_problems(&password).await?;
    if problems.is_empty() {
        return Ok(Ok(password));
    }
    let message = format!("The password does not meet the policy: {}", problems.join(" "));
    Ok(Err(report.failure(
        console,
        INVALID_PASSWORD,
        &message,
        json!({ "errors": { "password": problems } }),
    )))
}
