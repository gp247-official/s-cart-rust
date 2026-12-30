//! The marketplace from the command line: connect the site, search, update. The same services as the screens;
//! `gp247:ext-install --key` lives with the other install source in `commands`.
// @aidlc-unit plugin-manager
// @aidlc-story US-CLI-002
// @aidlc-story US-CLI-register-license
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-online-install
// @aidlc-adr ADR-system-cli-command-output-envelope

use laravel::console::{Console, command};
use serde_json::{Value, json};

use super::commands::{fail, group, lifecycle};
use crate::plugin_manager::application::catalog::catalog;
use crate::plugin_manager::application::lifecycle::{ExtensionLifecycle, LifecycleError, StagedStatus};
use crate::plugin_manager::application::marketplace::connection::{connect, connection_view};
use crate::plugin_manager::application::online_catalog::{BrowseFilters, browse};
use crate::plugin_manager::application::online_install::{OnlineIntent, OnlineOutcome, install_online};
use crate::plugin_manager::application::records::Actor;
use crate::plugin_manager::domain::errors::PackageProblem;
use crate::plugin_manager::domain::presence::Presence;
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::system_cli::{CommandReport, ErrorCode, OutputFormat, Precondition, run_reported};

/// Connect this site to the GP247 marketplace: registers the address in APP_URL and keeps the license encrypted
/// (never printed).
#[command("gp247:ext-register-license")]
pub async fn ext_register_license(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-register-license", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        if let Err(error) = connect(&Actor::cli()).await {
            return fail(console, report, error);
        }
        let view = connection_view().await?;
        let data = json!({ "site": view.site, "local_site": view.local_site, "readiness": view.readiness,
            "from_environment": view.from_environment });
        Ok(report.success(console, data, |console| {
            console.success(format!("{} is connected to the marketplace.", view.site));
            if view.from_environment {
                console.line("GP247_API_LICENSE is set and stays the one in use; remove it to use this connection.");
            }
            if view.local_site {
                console.line(
                    "This address only means something on this machine: set APP_URL to the shop's address, then connect again.",
                );
            }
        }))
    })
    .await
}

/// Search the marketplace; each line says what can be done with it on this site.
#[command("gp247:ext-search")]
pub async fn ext_search(
    /// `plugin` or `template`.
    kind: String,
    /// Words in the name or the key.
    #[arg(long, default_value = "")]
    keyword: String,
    /// Free extensions only.
    #[arg(long)]
    free: bool,
    /// Only what this core runs.
    #[arg(long)]
    compatible: bool,
    /// Page of the result.
    #[arg(long, default_value_t = 1)]
    page: u32,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-search", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let group = match group(console, report, &kind) {
            Ok(group) => group,
            Err(code) => return Ok(code),
        };
        let filters = BrowseFilters {
            keyword,
            free_only: free,
            compatible_only: compatible,
            page,
            ..BrowseFilters::default()
        };
        let service = lifecycle().await?;
        let view = match browse(&service, group, &filters).await? {
            Ok(view) => view,
            Err(error) => return fail(console, report, PackageProblem::from(error).into()),
        };
        let data = json!({
            "items": view.rows, "page": view.page, "last_page": view.last_page, "total": view.total,
        });
        Ok(report.success(console, data, |console| {
            for row in &view.rows {
                let price = if row.item.free { "free" } else { "paid" };
                let state = serde_json::to_value(&row.state).unwrap_or_default();
                let state = state["state"].as_str().unwrap_or_default().to_string();
                console.line(format!(
                    "{:<28} {:<10} {price:<5} {state:<18} {}",
                    row.item.key, row.item.version, row.item.name
                ));
            }
            console.line(format!(
                "Page {} of {}, {} in all.",
                view.page, view.last_page, view.total
            ));
        }))
    })
    .await
}

/// Update an extension from the marketplace, or every one with `--all`; nothing newer is a success.
#[command("gp247:ext-update")]
pub async fn ext_update(
    /// `plugin` or `template`.
    kind: Option<String>,
    /// Extension key.
    key: Option<String>,
    /// Every installed template and declarative plugin.
    #[arg(long)]
    all: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-update", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let service = lifecycle().await?;
        match (kind, key, all) {
            (None, None, true) => update_all(&service, console, report).await,
            (Some(kind), Some(key), false) => {
                let group = match group(console, report, &kind) {
                    Ok(group) => group,
                    Err(code) => return Ok(code),
                };
                match update_one(&service, group, &key).await {
                    Ok(outcome) => Ok(updated(console, report, vec![(key, outcome)], Vec::new())),
                    Err(error) => fail(console, report, error),
                }
            }
            _ => {
                let message = "name an extension (`plugin <key>`), or use --all".to_string();
                Ok(report.failure(
                    console,
                    ErrorCode::INVALID_INPUT,
                    &message,
                    json!({ "errors": { "key": [message] } }),
                ))
            }
        }
    })
    .await
}

/// Updates `(group, key)` as the operator.
async fn update_one(
    service: &ExtensionLifecycle,
    group: ExtensionGroup,
    key: &str,
) -> Result<OnlineOutcome, LifecycleError> {
    install_online(service, (group, key), None, OnlineIntent::Update, &Actor::cli()).await
}

/// Updates everything installed from a package; one failure does not stop the others.
async fn update_all(
    service: &ExtensionLifecycle,
    console: &mut Console,
    report: &mut CommandReport,
) -> laravel::Result<u8> {
    let mut done = Vec::new();
    let mut failed = Vec::new();
    for entry in catalog(service.active(), None).await? {
        let Some(group) = ExtensionGroup::parse(&entry.group).filter(|_| entry.presence == Some(Presence::Installed))
        else {
            continue;
        };
        match update_one(service, group, &entry.key).await {
            Ok(outcome) => done.push((entry.key, outcome)),
            Err(LifecycleError::Refused(problems)) => failed.push((entry.key, problems)),
            Err(LifecycleError::Failed(error)) => return Err(error),
        }
    }
    Ok(updated(console, report, done, failed))
}

/// Ends the run with what was updated, what had nothing newer and what failed.
fn updated(
    console: &mut Console,
    report: &mut CommandReport,
    done: Vec<(String, OnlineOutcome)>,
    failed: Vec<(String, Vec<PackageProblem>)>,
) -> u8 {
    let mut changed: Vec<Value> = Vec::new();
    let mut up_to_date: Vec<String> = Vec::new();
    for (key, outcome) in done {
        match outcome {
            OnlineOutcome::Staged(staged) => {
                changed.push(json!({ "key": key, "version": staged.version, "status": staged.status }));
            }
            OnlineOutcome::AlreadyPending { version } => {
                changed.push(json!({ "key": key, "version": version, "status": StagedStatus::PendingApproval }));
            }
            OnlineOutcome::UpToDate { .. } => up_to_date.push(key),
        }
    }
    let failures: Vec<Value> = failed
        .iter()
        .map(|(key, problems)| json!({ "key": key, "code": problems.first().map(|p| p.code), "problems": problems }))
        .collect();
    let data = json!({ "updated": changed, "up_to_date": up_to_date, "failed": failures });
    if let Some((key, problems)) = failed.first() {
        let reason = problems.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
        let message = format!("{} could not be updated; {key}: {reason}", failed.len());
        return report.failure(console, ErrorCode::new("update_failed"), &message, data);
    }
    report.success(console, data, |console| {
        for item in &changed {
            let waits = item["status"] == json!(StagedStatus::PendingApproval);
            console.line(format!(
                "{} {}{}",
                item["key"].as_str().unwrap_or_default(),
                item["version"].as_str().unwrap_or_default(),
                if waits {
                    " waits for approval (gp247:ext-approve)"
                } else {
                    " runs"
                }
            ));
        }
        for key in &up_to_date {
            console.line(format!("{key} is already up to date."));
        }
    })
}
