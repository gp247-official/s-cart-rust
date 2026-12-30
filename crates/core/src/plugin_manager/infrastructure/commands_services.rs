//! Commands of the B5b parts, on the `--json` contract of `gp247:*`: register an external service, refresh its
//! manifest, check its health, replace its shared key, save a per-plugin license, ask the marketplace for
//! updates. Approve / enable / disable / remove reuse `gp247:ext-approve`, `ext-enable`, `ext-disable`,
//! `ext-uninstall`. Secrets are read from an environment variable or standard input, never from arguments
//! (they would stay in the shell history).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-service-registration-and-health
// @aidlc-adr ADR-plugin-manager-marketplace-license-and-updates
// @aidlc-adr ADR-system-cli-command-output-envelope

use std::io::{BufRead, IsTerminal};

use laravel::console::{Console, command};
use serde_json::{Value, json};

use super::commands::{fail, group, lifecycle};
use crate::plugin_manager::application::lifecycle::LifecycleError;
use crate::plugin_manager::application::lifecycle_services::ServiceRegistration;
use crate::plugin_manager::application::marketplace::{local_items, save_license, update_check};
use crate::plugin_manager::application::records::Actor;
use crate::plugin_manager::application::service_health::{HealthOutcome, check_service};
use crate::plugin_manager::domain::errors::ProblemCode;
use crate::system_cli::{CommandReport, ErrorCode, Gate, OutputFormat, Precondition, confirm_or_refuse, run_reported};

/// Variable holding a service's shared key for `ext-service-add` / `ext-service-secret`.
pub const SECRET_ENV: &str = "GP247_SERVICE_SECRET";
/// Variable holding a license key for `ext-license`.
pub const LICENSE_ENV: &str = "GP247_EXTENSION_LICENSE";
/// Question of the confirmation gate.
const QUESTION: &str = "Apply this change now?";

/// The first line of standard input (trimmed) with `--stdin`; else the value of `variable`, else standard input; empty when
/// none is given.
///
/// WHY a flag: the framework puts `.env` into the variables, so a key left there wins over one that is piped in, and
/// reading a pipe unasked would take a line of the script that runs the command.
fn secret_input(variable: &str, stdin_only: bool) -> String {
    if !stdin_only
        && let Ok(value) = std::env::var(variable)
        && !value.trim().is_empty()
    {
        return value.trim().to_string();
    }
    let stdin = std::io::stdin();
    // WHY only when piped: in a terminal a silent read would hang; an empty secret is refused with a clear code.
    if stdin.is_terminal() {
        return String::new();
    }
    let mut line = String::new();
    // WHY ignore errors: no input simply means no secret, which is refused the same way.
    let _read = stdin.lock().read_line(&mut line);
    line.trim().to_string()
}

/// Register an external service plugin (P2); it then waits for `gp247:ext-approve plugin <key>`. The shared key
/// comes from `GP247_SERVICE_SECRET` or standard input.
#[command("gp247:ext-service-add")]
pub async fn ext_service_add(
    /// Base URL of the service (https).
    url: String,
    /// The service runs on this server's private network.
    #[arg(long)]
    allow_private_network: bool,
    /// Do not ask for confirmation (required with --json or without a terminal).
    #[arg(long)]
    force: bool,
    /// Read the key from standard input, whatever the variable (or `.env`) holds.
    #[arg(long)]
    stdin: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-service-add", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        if allow_private_network {
            let consequences = format!("{url} may be on this server's private network.");
            if let Gate::Stop(code) = confirm_or_refuse(console, report, QUESTION, &consequences, force).await? {
                return Ok(code);
            }
        }
        let input = ServiceRegistration {
            base_url: url.clone(),
            secret: secret_input(SECRET_ENV, stdin),
            allow_private_network,
        };
        match lifecycle().await?.register_service(&input, &Actor::cli()).await {
            Ok(staged) => {
                let data = json!({ "key": staged.key, "version": staged.version, "pending": !staged.active });
                Ok(report.success(console, data, |console| {
                    console.success(format!(
                        "{} {} is registered; approve it with gp247:ext-approve plugin {}.",
                        staged.key, staged.version, staged.key
                    ));
                }))
            }
            Err(error) => fail(console, report, error),
        }
    })
    .await
}

/// Read the manifest of a service again (same capabilities: runs at once; new ones: wait for approval).
#[command("gp247:ext-service-refresh")]
pub async fn ext_service_refresh(
    /// Service key.
    key: String,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-service-refresh", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        match lifecycle().await?.refresh_service(&key, &Actor::cli()).await {
            Ok(staged) => {
                let data = json!({ "key": staged.key, "version": staged.version, "pending": !staged.active });
                Ok(report.success(console, data, |console| {
                    console.success(format!("{} {} refreshed.", staged.key, staged.version));
                }))
            }
            Err(error) => fail(console, report, error),
        }
    })
    .await
}

/// Check the health of a service now (counts towards hiding it after repeated failures).
#[command("gp247:ext-service-check")]
pub async fn ext_service_check(
    /// Service key.
    key: String,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-service-check", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        match check_service(&key).await {
            HealthOutcome::Healthy { version } => Ok(report.success(
                console,
                json!({ "key": key, "healthy": true, "version": version }),
                |console| console.success(format!("{key} answers.")),
            )),
            HealthOutcome::Failing { code } => {
                let message = format!("{key} does not answer ({code})");
                Ok(report.failure(
                    console,
                    ErrorCode::new("service_unhealthy"),
                    &message,
                    json!({ "key": key, "healthy": false, "code": code }),
                ))
            }
            HealthOutcome::Unknown => {
                let message = format!("{key} is not a registered service");
                Ok(report.failure(console, ErrorCode::new("not_found"), &message, Value::Null))
            }
        }
    })
    .await
}

/// Replace the shared key of a service after the service accepted it; the key comes from
/// `GP247_SERVICE_SECRET` or standard input.
#[command("gp247:ext-service-secret")]
pub async fn ext_service_secret(
    /// Service key.
    key: String,
    /// Do not ask for confirmation (required with --json or without a terminal).
    #[arg(long)]
    force: bool,
    /// Read the key from standard input, whatever the variable (or `.env`) holds.
    #[arg(long)]
    stdin: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-service-secret", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let consequences = format!("Calls to {key} will be signed with the new key.");
        if let Gate::Stop(code) = confirm_or_refuse(console, report, QUESTION, &consequences, force).await? {
            return Ok(code);
        }
        let secret = secret_input(SECRET_ENV, stdin);
        match lifecycle()
            .await?
            .set_service_secret(&key, &secret, &Actor::cli())
            .await
        {
            Ok(()) => Ok(report.success(console, json!({ "key": key }), |console| {
                console.success(format!("The key of {key} is replaced."));
            })),
            Err(error) => fail(console, report, error),
        }
    })
    .await
}

/// Save (or `--clear`) the license of a paid extension and check it with the marketplace; the key comes from
/// `GP247_EXTENSION_LICENSE` or standard input. A refused license only warns.
#[command("gp247:ext-license")]
pub async fn ext_license(
    /// `plugin` or `template`.
    kind: String,
    /// Extension key.
    key: String,
    /// Remove the stored license.
    #[arg(long)]
    clear: bool,
    /// Read the key from standard input, whatever the variable (or `.env`) holds.
    #[arg(long)]
    stdin: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-license", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let group = match group(console, report, &kind) {
            Ok(group) => group,
            Err(code) => return Ok(code),
        };
        let snapshot = lifecycle().await?.active().current().await;
        if snapshot.get(group, &key).is_none() {
            let message = format!("{key} is not running here");
            return Ok(report.failure(console, ErrorCode::new("not_found"), &message, Value::Null));
        }
        let license = if clear {
            None
        } else {
            Some(secret_input(LICENSE_ENV, stdin))
        };
        if license
            .as_deref()
            .is_some_and(|l| !crate::plugin_manager::domain::license::valid_license_key(l))
        {
            let message = "the license key is empty or malformed".to_string();
            return Ok(report.failure(
                console,
                ErrorCode::INVALID_INPUT,
                &message,
                json!({ "errors": { "license": [message] } }),
            ));
        }
        let status = save_license(group, &key, license.as_deref(), &Actor::cli()).await?;
        if status.as_ref().is_some_and(|s| s.checked && !s.valid) {
            let message = "the marketplace refused the license; the stored one is kept".to_string();
            return Ok(report.failure(
                console,
                ErrorCode::new("license_refused"),
                &message,
                json!({ "key": key, "license": status }),
            ));
        }
        Ok(report.success(
            console,
            json!({ "key": key, "license": status }),
            |console| match &status {
                None => console.success(format!("The license of {key} is removed.")),
                Some(status) if status.valid => console.success(format!("The license of {key} is valid.")),
                Some(status) if !status.checked => console.line("The marketplace could not check the license; saved."),
                Some(_) => console.line("The marketplace refused the license; the plugin keeps running."),
            },
        ))
    })
    .await
}

/// Ask the marketplace for newer releases of what runs here (`gp247:ext-update` installs them).
#[command("gp247:ext-check-update")]
pub async fn ext_check_update(#[command(flatten)] format: OutputFormat, console: &mut Console) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-check-update", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let snapshot = lifecycle().await?.active().current().await;
        let result = update_check(local_items(&snapshot), true).await;
        let refusal = match result.error.as_deref() {
            None => None,
            Some("marketplace_not_connected") => Some(ProblemCode::MarketplaceNotConnected),
            Some("marketplace_off") => Some(ProblemCode::MarketplaceOff),
            Some("marketplace_refused") => Some(ProblemCode::MarketplaceRefused),
            Some(_) => {
                let message = "the marketplace could not be reached".to_string();
                return Ok(report.failure(console, ErrorCode::new("check_failed"), &message, Value::Null));
            }
        };
        if let Some(code) = refusal {
            return fail(
                console,
                report,
                LifecycleError::refused(code, "no update was looked for"),
            );
        }
        Ok(
            report.success(console, json!({ "updates": result.notices }), |console| {
                if result.notices.is_empty() {
                    console.line("Everything is up to date.");
                }
                for notice in &result.notices {
                    console.line(format!("{:<28} {} -> {}", notice.key, notice.current, notice.available));
                }
            }),
        )
    })
    .await
}
