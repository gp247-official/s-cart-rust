//! `gp247:install`, `gp247:update`, `gp247:env-init` and `gp247:health`.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-story US-installer-deploy-single-binary-install
// @aidlc-story US-DEP-006
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-adr ADR-installer-deploy-install-state-and-idempotency
// @aidlc-adr ADR-installer-deploy-destructive-migration-gate
// @aidlc-adr ADR-installer-deploy-generated-environment-secrets
// @aidlc-adr ADR-installer-deploy-process-heartbeat-health

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::config::server::Server;
use laravel::console::{Console, PromptError, clap, command};
use laravel::container::Inject;
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use serde_json::{Value, json};

use crate::compat_foundation::domain::store_host::normalize_host;
use crate::installer_deploy::application::config::InstallConfig;
use crate::installer_deploy::application::heartbeat::age_secs;
use crate::installer_deploy::application::install::{FirstAdministrator, Refused, has_administrator, install};
use crate::installer_deploy::application::preflight::{has_failure, run_preflight};
use crate::installer_deploy::application::steps::{InstallContext, InstallSteps, StepReport};
use crate::installer_deploy::application::update::{UpdatePlan, update};
use crate::installer_deploy::domain::environment::{Secrets, SiteAddress, Target, production_environment};
use crate::installer_deploy::domain::heartbeat::Process;
use crate::system_cli::application::report::print_always;
use crate::system_cli::domain::health::{DoctorRow, DoctorStatus};
use crate::system_cli::infrastructure::commands::{CHECKS_FAILED, INVALID_PASSWORD};
use crate::system_cli::{
    CommandReport, ErrorCode, Gate, InstallProbe, InstallState, OutputFormat, PasswordInput, Precondition,
    confirm_or_refuse, read_password, run_reported,
};

/// `gp247:install` on a site that exists.
pub const ALREADY_INSTALLED: ErrorCode = ErrorCode::new("already_installed");
/// Another install or update runs on the same database.
pub const OPERATION_IN_PROGRESS: ErrorCode = ErrorCode::new("operation_in_progress");
/// A migration failed.
pub const MIGRATION_FAILED: ErrorCode = ErrorCode::new("migration_failed");
/// A data step failed.
pub const STEP_FAILED: ErrorCode = ErrorCode::new("step_failed");
/// The update would lose data and no backup was confirmed.
pub const BACKUP_REQUIRED: ErrorCode = ErrorCode::new("backup_required");
/// Something that must happen before an update (a backup) failed.
pub const BEFORE_CHANGE_FAILED: ErrorCode = ErrorCode::new("before_change_failed");
/// `gp247:env-init` would have to overwrite a file.
pub const FILE_EXISTS: ErrorCode = ErrorCode::new("file_exists");
/// `gp247:env-init` could not write the file.
pub const FILE_NOT_WRITTEN: ErrorCode = ErrorCode::new("file_not_written");
/// `gp247:health`: the process does not answer.
pub const UNHEALTHY: ErrorCode = ErrorCode::new("unhealthy");
/// Question of the confirmation gate of `gp247:install`.
pub const INSTALL_QUESTION: &str = "Install the site on this database?";
/// Question asked when the administrator's email is not given.
pub const EMAIL_QUESTION: &str = "Email of the administrator (password reset links go there)";
/// Prompt of `--admin-password-stdin` on a terminal.
pub const ADMIN_PASSWORD_PROMPT: &str = "Password of the administrator";
/// Confirmation prompt of `--admin-password-stdin` on a terminal.
pub const ADMIN_PASSWORD_AGAIN_PROMPT: &str = "Type the password again";
/// Longest wait for the web server in `gp247:health web`.
const HEALTH_TIMEOUT: Duration = Duration::from_secs(3);
/// Longest wait for the home page: the first one after a start reads and prepares the template.
const HOME_PAGE_TIMEOUT: Duration = Duration::from_secs(15);
/// Most bytes read while looking for the end of the headers.
const LONGEST_HEAD: usize = 64 * 1024;
/// Length of generated service passwords: letters and digits, about 238 bits.
const SERVICE_PASSWORD_LENGTH: usize = 40;

/// Install S-Cart on the database of this server: tables, first data and the administrator. Refuses a site that is
/// already installed.
#[command("gp247:install")]
pub async fn install_command(
    /// Only check the server and its settings; write nothing.
    #[arg(long)]
    check: bool,
    /// Do not ask for confirmation (required with --json or without a terminal). Never reinstalls an existing site.
    #[arg(long)]
    force: bool,
    /// Login name of the administrator.
    #[arg(long, default_value = "admin")]
    admin_username: String,
    /// Email of the administrator; asked for on a terminal when missing.
    #[arg(long)]
    admin_email: Option<String>,
    /// Read the administrator's password from stdin (one line) instead of generating one.
    #[arg(long)]
    admin_password_stdin: bool,
    /// Start empty: no sample pages, links, banners or home page blocks.
    #[arg(long)]
    no_sample_content: bool,
    #[command(flatten)] format: OutputFormat,
    steps: Inject<InstallSteps>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:install", format);
    run_reported(console, &mut report, async |console, report| {
        let rows = run_preflight().await;
        if check || has_failure(&rows) {
            return Ok(report_preflight(console, report, &rows, check));
        }
        let state = InstallProbe::state().await?;
        if state == InstallState::Installed {
            return Ok(refuse(console, report, Refused::AlreadyInstalled));
        }
        let administrator = if state == InstallState::Prepared && has_administrator().await? {
            None
        } else {
            let email = match admin_email {
                Some(email) => email,
                None => ask_email(console, report).await?,
            };
            let password = if admin_password_stdin {
                match typed_password(console, report).await? {
                    Ok(password) => Some(password),
                    Err(code) => return Ok(code),
                }
            } else {
                None
            };
            match FirstAdministrator::new(&admin_username, &email, password, state).await? {
                Ok(account) => Some(account),
                Err(errors) => return Ok(report.invalid_input(console, &errors)),
            }
        };
        let consequences = consequences().await?;
        if let Gate::Stop(code) = confirm_or_refuse(console, report, INSTALL_QUESTION, &consequences, force).await? {
            return Ok(code);
        }
        for row in rows
            .iter()
            .filter(|row| row.status == DoctorStatus::Warn)
        {
            report.warn(console, format!("{}: {}", row.name, row.detail));
        }
        let context = InstallContext {
            sample_content: !no_sample_content,
            ..laravel::config().section::<InstallConfig>().context()
        };
        let outcome = match install(&steps, &context, administrator).await? {
            Ok(outcome) => outcome,
            Err(refused) => return Ok(refuse(console, report, refused)),
        };
        let created = outcome.administrator;
        if !outcome.manageable {
            report.warn(
                console,
                "No active account has the administrator role, so nobody can manage the site; give it with `gp247:admin-role`.",
            );
        }
        let data = json!({
            "migrations": outcome.migrations,
            "steps": outcome.steps,
            "admin": created.as_ref().map(|admin| json!({
                "username": admin.username,
                "email": admin.email,
                "password": admin.password,
            })),
        });
        let url = laravel::config().app.url.clone();
        Ok(report.success(console, data, |console| {
            console.info(format!("{} migration(s) ran.", outcome.migrations.len()));
            print_steps(console, &outcome.steps);
            console.success(format!("The site is installed at {url}."));
            let Some(admin) = created else {
                console.info("The database already had an administrator; no account was created.");
                return;
            };
            // WHY print_always: a generated password is shown only once; `--quiet` must not swallow it.
            print_always(console, format!("Username: {}", admin.username));
            if let Some(password) = admin.password {
                print_always(console, format!("Password: {password}"));
                console.warn("The password is shown only once; store it now.");
            }
        }))
    })
    .await
}

/// Bring the installed site to the version of this binary: migrations, new labels, settings and permissions. Safe to
/// repeat; never touches what the owner changed. Stops before an update that loses data unless a backup is confirmed.
#[command("gp247:update")]
pub async fn update_command(
    /// Only tell what the update would do and whether it may run; write nothing.
    #[arg(long)]
    check: bool,
    /// You have a backup of the database you can restore: allows migrations that lose data.
    #[arg(long)]
    backup_confirmed: bool,
    #[command(flatten)] format: OutputFormat,
    steps: Inject<InstallSteps>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:update", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        if check {
            return report_plan(console, report, backup_confirmed).await;
        }
        let context = laravel::config().section::<InstallConfig>().context();
        let outcome = match update(&steps, &context, backup_confirmed).await? {
            Ok(outcome) => outcome,
            Err(refused) => return Ok(refuse(console, report, refused)),
        };
        if !outcome.workers_signalled {
            report.warn(
                console,
                "The queue workers were not told to restart; restart them yourself.",
            );
        }
        let data = serde_json::to_value(&outcome)?;
        Ok(report.success(console, data, |console| {
            for migration in &outcome.migrations {
                console.info(format!("Migrated {migration}"));
            }
            print_steps(console, &outcome.steps);
            for extension in &outcome.extensions {
                console.info(format!("{}: {} -> {}", extension.key, extension.from, extension.to));
            }
            console.success("The site is up to date.");
        }))
    })
    .await
}

/// Tells what an update would run and ends the run: `backup_required` when it would stop.
async fn report_plan(console: &mut Console, report: &mut CommandReport, backup_confirmed: bool) -> laravel::Result<u8> {
    // WHY again: `require` only looks for the tables; without the root store the update itself would refuse.
    if InstallProbe::state().await? != InstallState::Installed {
        return Ok(refuse(console, report, Refused::NotInstalled));
    }
    let plan = UpdatePlan::read().await?;
    if !plan.allows(backup_confirmed) {
        return Ok(refuse(console, report, Refused::BackupRequired(plan)));
    }
    Ok(report.success(console, plan_data(&plan), |console| {
        for migration in &plan.migrations {
            console.info(format!("Will run {migration}"));
        }
        let waiting = plan.migrations.len();
        console.success(format!(
            "The update can run: {waiting} migration(s) waiting. Nothing was changed."
        ));
    }))
}

/// `data` of `gp247:update --check`. The two counts are there for scripts that read one line of text.
fn plan_data(plan: &UpdatePlan) -> Value {
    json!({
        "pending_count": plan.migrations.len(),
        "breaking_count": plan.breaking.len(),
        "migrations": plan.migrations,
        "breaking": plan.breaking,
    })
}

/// Prints the preflight rows and ends the run: `checks_failed` when one of them stops the install, or
/// `database_unreachable`, as every other command says, when an install (not `only_checking`) finds no database.
fn report_preflight(console: &mut Console, report: &mut CommandReport, rows: &[DoctorRow], only_checking: bool) -> u8 {
    let no_database = rows
        .iter()
        .any(|row| row.name == "database" && row.status == DoctorStatus::Fail);
    let code = if no_database && !only_checking {
        ErrorCode::DATABASE_UNREACHABLE
    } else {
        CHECKS_FAILED
    };
    let data = json!({ "checks": rows });
    if !report.is_json() {
        console.table(
            ["Check", "Status", "Detail"],
            rows.iter()
                .map(|row| [row.name.clone(), row.status.label().to_string(), row.detail.clone()]),
        );
    }
    if has_failure(rows) {
        report.failure(
            console,
            code,
            "This server is not ready; fix the lines marked `fail` first. Nothing was changed.",
            data,
        )
    } else {
        report.success(console, data, |console| {
            console.success("This server is ready; nothing was changed.");
        })
    }
}

/// Prints the steps that added rows.
fn print_steps(console: &mut Console, steps: &[StepReport]) {
    for step in steps.iter().filter(|step| step.added > 0) {
        console.info(format!("{}: {} row(s) added", step.name, step.added));
    }
}

/// Asks for the administrator's email; without a terminal it stays empty and is refused with the other fields.
async fn ask_email(console: &mut Console, report: &CommandReport) -> laravel::Result<String> {
    if report.is_json() {
        return Ok(String::new());
    }
    match console.ask(EMAIL_QUESTION).await {
        Ok(email) => Ok(email),
        Err(PromptError::NonInteractive(_)) => Ok(String::new()),
        Err(error) => Err(error.into()),
    }
}

/// The password of `--admin-password-stdin`, or the exit code after reporting what is wrong with it.
async fn typed_password(console: &mut Console, report: &mut CommandReport) -> laravel::Result<Result<String, u8>> {
    Ok(
        match read_password(console, ADMIN_PASSWORD_PROMPT, ADMIN_PASSWORD_AGAIN_PROMPT).await? {
            PasswordInput::Given(password) => Ok(password),
            PasswordInput::Missing => Err(report.failure(
                console,
                ErrorCode::PASSWORD_REQUIRED,
                "No password was given; type it at the prompt or pipe one line to --admin-password-stdin.",
                Value::Null,
            )),
            PasswordInput::Mismatch => {
                Err(report.failure(console, INVALID_PASSWORD, "The two passwords differ.", Value::Null))
            }
        },
    )
}

/// Where the install will write, and whether the database holds tables of something else.
async fn consequences() -> laravel::Result<String> {
    let (database, server): (String, String) = db::query!(
        "SELECT current_database()::text, COALESCE(host(inet_server_addr()) || ':' || inet_server_port(), 'local socket')"
    )
    .select_as()
    .await?
    .into_iter()
    .next()
    .unwrap_or_default();
    let foreign = db::query!(
        "SELECT COUNT(*)::int8 FROM pg_catalog.pg_tables
         WHERE schemaname = current_schema() AND tablename NOT LIKE 'gp247\\_%' AND tablename NOT LIKE 'workflow%'
           AND tablename NOT IN ('migrations', 'users', 'password_reset_tokens', 'sessions', 'cache', 'cache_locks',
                                 'jobs', 'job_batches', 'failed_jobs', 'refreshed_database')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default();
    let migrations = InstallProbe::pending_migrations().await?;
    let mut text = format!(
        "This runs {migrations} migration(s) and adds the first data of a new site to database `{database}` on {server}. \
         It only adds; nothing is deleted."
    );
    if foreign > 0 {
        text.push_str(&format!(
            " The database already holds {foreign} table(s) of something else: make sure it is the right one."
        ));
    }
    Ok(text)
}

/// Reports why an install or update stopped; causes go to the log, never to the output.
fn refuse(console: &mut Console, report: &mut CommandReport, refused: Refused) -> u8 {
    match refused {
        Refused::AlreadyInstalled => report.failure(
            console,
            ALREADY_INSTALLED,
            "This site is already installed; nothing was changed. Use `gp247:update` after a new version; to start over, \
             point DATABASE_URL at an empty database.",
            Value::Null,
        ),
        Refused::NotInstalled => report.failure(
            console,
            ErrorCode::NOT_INSTALLED,
            "There is no site on this database yet; run `gp247:install` first.",
            Value::Null,
        ),
        Refused::Busy => report.failure(
            console,
            OPERATION_IN_PROGRESS,
            "Another install or update is running on this database; nothing was changed. Try again when it ends.",
            Value::Null,
        ),
        Refused::BackupRequired(plan) => {
            let losses: Vec<String> = plan
                .breaking
                .iter()
                .map(|migration| format!("{} ({})", migration.loses, migration.name))
                .collect();
            let message = format!(
                "This update cannot be undone without a backup; nothing was changed. It gives up: {}. Back up the database, \
                 make sure you can restore it, then run the command again with --backup-confirmed.",
                losses.join("; ")
            );
            report.failure(console, BACKUP_REQUIRED, &message, plan_data(&plan))
        }
        Refused::BeforeChange(cause) => {
            tracing::error!(error = %format!("{cause:#}"), "the update was stopped before it began");
            report.failure(
                console,
                BEFORE_CHANGE_FAILED,
                "What has to happen before an update failed; nothing was changed. The details are in the application log.",
                Value::Null,
            )
        }
        Refused::Migration(failed) => {
            tracing::error!(migration = %failed.name, error = %format!("{:#}", failed.cause), "migration failed");
            let name = if failed.name.is_empty() {
                "The migrations could not start".to_string()
            } else {
                format!("Migration `{}` failed", failed.name)
            };
            let message = format!(
                "{name}; no data was added. The details are in the application log. Migrations that finished stay \
                 applied: fix the cause and run the command again."
            );
            let data = json!({ "migration": failed.name, "completed": failed.completed });
            report.failure(console, MIGRATION_FAILED, &message, data)
        }
        Refused::Step(failed) => {
            tracing::error!(step = failed.name, error = %format!("{:#}", failed.cause), "install step failed");
            let message = format!(
                "Step `{}` failed; the details are in the application log. Fix the cause and run the command again.",
                failed.name
            );
            report.failure(console, STEP_FAILED, &message, json!({ "step": failed.name }))
        }
        Refused::Administrator(errors) => report.invalid_input(console, &errors),
    }
}

/// `--target` of `gp247:env-init`.
#[derive(Debug, Clone, Copy, Default, clap::ValueEnum)]
pub enum EnvironmentTarget {
    /// The Docker Compose stack of `deploy/docker`.
    #[default]
    Docker,
    /// The binary with systemd.
    Systemd,
}

/// Create the settings file (`.env`) of a production site with new random keys and passwords. Never overwrites a file.
#[command("gp247:env-init")]
pub async fn env_init_command(
    /// Address of the site, such as https://shop.example.com.
    #[arg(long)]
    url: String,
    /// File to create.
    #[arg(long, default_value = ".env")]
    output: PathBuf,
    /// How the site will run.
    #[arg(long, value_enum, default_value_t)]
    target: EnvironmentTarget,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:env-init", format);
    run_reported(console, &mut report, async |console, report| {
        let Some(address) = SiteAddress::parse(&url) else {
            let message = "The address must look like https://shop.example.com, without a path.";
            let data = json!({ "errors": { "url": [message] } });
            return Ok(report.failure(console, ErrorCode::INVALID_INPUT, message, data));
        };
        if address.is_sample() {
            let message =
                format!("{address} is the address of the guide; put the domain of your own site in its place.");
            let data = json!({ "errors": { "url": [message] } });
            return Ok(report.failure(console, ErrorCode::INVALID_INPUT, &message, data));
        }
        let target = match target {
            EnvironmentTarget::Docker => Target::Docker,
            EnvironmentTarget::Systemd => Target::Systemd,
        };
        let secrets = Secrets {
            app_key: Encrypter::generate_key(laravel::config().app.cipher),
            secret_key: Encrypter::generate_key(Cipher::Aes256Gcm),
            database_password: laravel::str::random(SERVICE_PASSWORD_LENGTH),
            redis_password: laravel::str::random(SERVICE_PASSWORD_LENGTH),
        };
        let product = laravel::config().section::<InstallConfig>().product_name.clone();
        let contents = production_environment(target, &address, &product, &secrets);
        let shown = output.display().to_string();
        match create_private_file(&output, &contents) {
            Ok(()) => Ok(report.success(console, json!({ "file": shown }), |console| {
                console.success(format!("Created {shown} with new keys and passwords."));
                console.warn("Keep a copy outside this server: without its keys, saved secrets cannot be read again.");
            })),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let message = format!(
                    "{shown} exists and was left as it is; its keys protect saved data. To change the address of the \
                     site, edit {} in that file.",
                    target.address_settings()
                );
                Ok(report.failure(console, FILE_EXISTS, &message, json!({ "file": shown })))
            }
            Err(error) => {
                let message = format!("Cannot write {shown} ({}).", error.kind());
                Ok(report.failure(console, FILE_NOT_WRITTEN, &message, json!({ "file": shown })))
            }
        }
    })
    .await
}

/// Writes `contents` to a new file only its owner can read.
///
/// # Errors
///
/// `AlreadyExists` when there is anything at `path`; other write failures (the unfinished file is removed).
fn create_private_file(path: &Path, contents: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    // WHY create_new: it fails on an existing file or link, also when one appears at the last moment.
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    let written = file.write_all(contents.as_bytes()).and_then(|()| file.sync_all());
    if written.is_err() {
        drop(file);
        // The file was created just above by this call, so removing it loses nothing.
        std::fs::remove_file(path)?;
    }
    written
}

/// Process `gp247:health` asks about.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum HealthTarget {
    /// The web server of this machine or container.
    Web,
    /// The queue worker.
    Worker,
    /// The scheduler.
    Scheduler,
}

/// Tell whether a process of the site runs (exit 0) or not (exit 1); made for container health checks.
#[command("gp247:health")]
pub async fn health_command(
    /// Process to ask about.
    #[arg(value_enum)]
    process: HealthTarget,
    /// With `web`: also open the home page of the site, as a visitor would. A page that fails to render is not healthy; a shop
    /// its owner closed for maintenance is.
    #[arg(long)]
    storefront: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:health", format);
    run_reported(console, &mut report, async |console, report| {
        let (alive, detail) = match process {
            HealthTarget::Web => {
                let port = laravel::config().section::<Server>().port;
                let host = url_host(&laravel::config().app.url);
                let up = laravel::task::spawn_blocking(move || {
                    web_answers(port) && (!storefront || home_page_opens(port, &host))
                })
                .await?;
                let what = if storefront {
                    "web server and home page"
                } else {
                    "web server"
                };
                (up, format!("{what} on port {port}"))
            }
            HealthTarget::Worker => beating(Process::Worker).await?,
            HealthTarget::Scheduler => beating(Process::Scheduler).await?,
        };
        let data = json!({ "healthy": alive, "detail": detail });
        Ok(if alive {
            report.success(console, data, |console| console.info(format!("{detail}: running")))
        } else {
            report.failure(console, UNHEALTHY, &format!("{detail}: not running"), data)
        })
    })
    .await
}

/// Whether `process` is alive, and what its last heartbeat says.
async fn beating(process: Process) -> laravel::Result<(bool, String)> {
    let age = age_secs(process).await?;
    Ok((process.is_alive(age), process.assess(age).detail))
}

/// Whether the server on this machine answers `/up` with 200.
fn web_answers(port: u16) -> bool {
    answer_head(port, "/up", "localhost", HEALTH_TIMEOUT).is_ok_and(|head| status_of(&head) == Some(200))
}

/// Whether the server on this machine shows the home page of the site at `host`.
fn home_page_opens(port: u16, host: &str) -> bool {
    answer_head(port, "/", host, HOME_PAGE_TIMEOUT).is_ok_and(|head| shows_a_page(&head))
}

/// Host of `url` as a browser sends it, without the port; the store is looked up by it.
fn url_host(url: &str) -> String {
    match normalize_host(url) {
        Some(address) if address.contains(':') => format!("[{address}]"),
        Some(host) => host,
        None => "localhost".to_string(),
    }
}

/// Status line and headers the server on this machine answers `path` of `host` with.
fn answer_head(port: u16, path: &str, host: &str, timeout: Duration) -> std::io::Result<String> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, HEALTH_TIMEOUT)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(HEALTH_TIMEOUT))?;
    stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes())?;
    let mut head = Vec::new();
    let mut part = [0_u8; 1024];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") && head.len() < LONGEST_HEAD {
        match stream.read(&mut part)? {
            0 => break,
            read => head.extend_from_slice(&part[..read]),
        }
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}

/// Status code of an answer.
fn status_of(head: &str) -> Option<u16> {
    head.strip_prefix("HTTP/1.1 ")?.get(..3)?.parse().ok()
}

/// Whether an answer is a page for visitors: also a redirect, and the notice of a shop closed for maintenance, which is the
/// `503` that says when to come back. A page that could not be rendered answers `503` without saying so.
fn shows_a_page(head: &str) -> bool {
    match status_of(head) {
        Some(503) => head.to_ascii_lowercase().contains("\r\nretry-after:"),
        Some(status) => status < 400,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    /// A server that answers one request with `status`.
    fn one_answer(status: &'static str) -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("free port");
        let port = listener.local_addr().expect("address").port();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("client");
            let mut request = [0_u8; 512];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").as_bytes());
        });
        port
    }

    #[test]
    fn the_web_server_is_healthy_only_when_it_answers_ok() {
        assert!(web_answers(one_answer("200 OK")));
        assert!(!web_answers(one_answer("503 Service Unavailable")));
        let closed = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("free port");
        let port = closed.local_addr().expect("address").port();
        drop(closed);
        assert!(!web_answers(port));
    }

    #[test]
    fn the_home_page_opens_unless_it_fails() {
        for opens in [
            "200 OK",
            "302 Found\r\nLocation: /en",
            "503 Service Unavailable\r\nRetry-After: 3600",
        ] {
            assert!(home_page_opens(one_answer(opens), "shop.example.com"), "{opens}");
        }
        for fails in [
            "500 Internal Server Error",
            "503 Service Unavailable",
            "400 Bad Request",
            "404 Not Found",
        ] {
            assert!(!home_page_opens(one_answer(fails), "shop.example.com"), "{fails}");
        }
    }

    #[test]
    fn the_home_page_is_asked_at_the_address_of_the_site() {
        assert_eq!(url_host("https://Shop.example.com:8443/"), "shop.example.com");
        assert_eq!(url_host("http://[2001:db8::1]:8080"), "[2001:db8::1]");
        assert_eq!(url_host(""), "localhost");
    }

    #[test]
    fn a_settings_file_is_created_once_and_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("gp247-env-{}-{}", std::process::id(), laravel::str::random(8)));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join(".env");
        create_private_file(&path, "A=1\n").expect("created");
        let again = create_private_file(&path, "A=2\n").expect_err("refused");
        assert_eq!(again.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "A=1\n");
        std::fs::remove_dir_all(&dir).expect("clean up");
    }
}
