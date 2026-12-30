//! `gp247:ext-*` commands: the same lifecycle service as the admin screens, on the shared output contract
//! (`--json`, stable error codes) and behind the confirmation gate for every change.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-001
// @aidlc-story US-PLG-local-install-publishes-assets
// @aidlc-story US-PLG-orphan-forget-registration
// @aidlc-story US-PLG-remove-not-installed
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events
// @aidlc-adr ADR-system-cli-command-output-envelope
// @aidlc-adr ADR-system-cli-confirmation-gate

use std::path::PathBuf;

use laravel::console::{Console, command};
use laravel::container::Inject;
use serde_json::{Value, json};

use super::commands_services::LICENSE_ENV;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::application::catalog::{capabilities_of, catalog};
use crate::plugin_manager::application::lifecycle::{
    ExtensionLifecycle, LifecycleError, LifecycleResult, PackageSource, Staged, StagedStatus,
};
use crate::plugin_manager::application::online_install::{OnlineIntent, OnlineOutcome, install_online};
use crate::plugin_manager::application::records::{Actor, find_record};
use crate::plugin_manager::application::service_records::find_service;
use crate::plugin_manager::application::signing::{
    read_public_key_file, read_secret_key_file, sign_directory, write_key_pair,
};
use crate::plugin_manager::application::trusted_keys::load_trusted_keys;
use crate::plugin_manager::domain::errors::ProblemCode;
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::system_cli::{CommandReport, ErrorCode, Gate, OutputFormat, Precondition, confirm_or_refuse, run_reported};

/// Question of the confirmation gate.
const QUESTION: &str = "Apply this change now?";

/// The lifecycle service.
pub(super) async fn lifecycle() -> laravel::Result<Inject<ExtensionLifecycle>> {
    laravel::resolve::<ExtensionLifecycle>().await
}

/// Ends the run with the lifecycle error: its stable code and the problems in `data.problems`.
pub(super) fn fail(console: &mut Console, report: &mut CommandReport, error: LifecycleError) -> laravel::Result<u8> {
    match error {
        LifecycleError::Refused(problems) => {
            let code = problems.first().map_or("refused", |p| p.code.as_str());
            let mut message = problems
                .iter()
                .map(|p| format!("{}: {}", p.code.as_str(), p.detail))
                .collect::<Vec<_>>()
                .join("; ");
            if matches!(code, "marketplace_not_connected" | "marketplace_refused") {
                message.push_str(" -> run gp247:ext-register-license to connect this site");
            }
            Ok(report.failure(console, ErrorCode::new(code), &message, json!({ "problems": problems })))
        }
        LifecycleError::Failed(error) => Err(error),
    }
}

/// Parses the `<type>` argument; `invalid_input` when it is not `plugin` or `template`.
pub(super) fn group(console: &mut Console, report: &mut CommandReport, text: &str) -> Result<ExtensionGroup, u8> {
    ExtensionGroup::from_slug(text).ok_or_else(|| {
        let message = format!("unknown type `{text}`; use plugin or template");
        report.failure(
            console,
            ErrorCode::INVALID_INPUT,
            &message,
            json!({ "errors": { "type": [message] } }),
        )
    })
}

/// List every extension of the four tiers with its state.
#[command("gp247:ext-list")]
pub async fn ext_list(
    /// Only `plugin` or `template`.
    #[arg(long = "type")]
    kind: Option<String>,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-list", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let only = match kind.as_deref() {
            Some(text) => match group(console, report, text) {
                Ok(group) => Some(group),
                Err(code) => return Ok(code),
            },
            None => None,
        };
        let service = lifecycle().await?;
        let entries = catalog(service.active(), only).await?;
        let data = json!({ "extensions": entries });
        Ok(report.success(console, data, |console| {
            for entry in &entries {
                console.line(format!(
                    "{:<9} {:<3} {:<28} active={} pending={} enabled={}",
                    entry.group,
                    entry.tier_label,
                    entry.key,
                    entry.active_version.as_deref().unwrap_or("-"),
                    entry.pending_version.as_deref().unwrap_or("-"),
                    entry.enabled
                ));
            }
        }))
    })
    .await
}

/// Install a signed package (`.zip` or directory), or with `--key` an extension of the marketplace; it runs at once
/// unless it asks for new permissions. The license of a paid extension comes from `GP247_EXTENSION_LICENSE` or
/// `gp247:ext-license`.
#[command("gp247:ext-install")]
pub async fn ext_install(
    /// Path of the `.zip` or of the package directory.
    path: Option<PathBuf>,
    /// Key of a marketplace extension (instead of a path).
    #[arg(long)]
    key: Option<String>,
    /// `plugin` or `template` (with `--key`).
    #[arg(long = "type")]
    kind: Option<String>,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-install", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let result = match (path, key, kind) {
            (Some(path), None, None) => {
                let source = if path.is_dir() {
                    PackageSource::Directory(path)
                } else {
                    PackageSource::Zip(path)
                };
                lifecycle().await?.stage(source, &Actor::cli()).await
            }
            (None, Some(key), Some(kind)) => match group(console, report, &kind) {
                Ok(group) => install_from_marketplace(group, &key).await,
                Err(code) => return Ok(code),
            },
            _ => {
                let message = "give a package path, or --key with --type plugin|template".to_string();
                return Ok(report.failure(
                    console,
                    ErrorCode::INVALID_INPUT,
                    &message,
                    json!({ "errors": { "path": [message] } }),
                ));
            }
        };
        match result {
            Ok(staged) => {
                let data = serde_json::to_value(&staged).unwrap_or(Value::Null);
                Ok(report.success(console, data, |console| {
                    console.success(format!(
                        "{} {} staged: {:?}.",
                        staged.key, staged.version, staged.status
                    ));
                }))
            }
            Err(error) => fail(console, report, error),
        }
    })
    .await
}

/// Installs `(group, key)` from the marketplace; a version already waiting for approval is reported as it stands.
async fn install_from_marketplace(group: ExtensionGroup, key: &str) -> LifecycleResult<Staged> {
    let service = lifecycle().await?;
    let license = std::env::var(LICENSE_ENV).ok();
    let target = (group, key);
    match install_online(
        &service,
        target,
        license.as_deref(),
        OnlineIntent::Install,
        &Actor::cli(),
    )
    .await?
    {
        OnlineOutcome::Staged(staged) => Ok(staged),
        OnlineOutcome::AlreadyPending { version } | OnlineOutcome::UpToDate { version } => {
            let record = find_record(group, key)
                .await?
                .ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, key))?;
            let permissions = record.pending_permissions().unwrap_or_default();
            Ok(Staged {
                group,
                key: key.to_string(),
                version,
                status: StagedStatus::PendingApproval,
                permissions: permissions.names().to_vec(),
                origins: permissions.origins().to_vec(),
                permissions_hash: record.pending_permissions_hash.unwrap_or_default(),
                warnings: Vec::new(),
            })
        }
    }
}

/// Register a version already on disk (`<storage>/<key>/<version>/`, copied by hand) after the same checks.
#[command("gp247:ext-adopt")]
pub async fn ext_adopt(
    /// `plugin` or `template`.
    kind: String,
    /// Extension key.
    key: String,
    /// Version directory name.
    version: String,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-adopt", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let group = match group(console, report, &kind) {
            Ok(group) => group,
            Err(code) => return Ok(code),
        };
        match lifecycle()
            .await?
            .adopt_local(group, &key, &version, &Actor::cli())
            .await
        {
            Ok(staged) => {
                let data = serde_json::to_value(&staged).unwrap_or(Value::Null);
                Ok(report.success(console, data, |console| {
                    console.success(format!(
                        "{} {} staged: {:?}.",
                        staged.key, staged.version, staged.status
                    ));
                }))
            }
            Err(error) => fail(console, report, error),
        }
    })
    .await
}

/// Approve the permissions of the version waiting for approval and run it.
#[command("gp247:ext-approve")]
pub async fn ext_approve(
    /// `plugin` or `template`.
    kind: String,
    /// Extension key.
    key: String,
    /// Do not ask for confirmation (required with --json or without a terminal).
    #[arg(long)]
    force: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-approve", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let group = match group(console, report, &kind) {
            Ok(group) => group,
            Err(code) => return Ok(code),
        };
        let record = find_record(group, &key).await?;
        let pending = record.as_ref().and_then(|r| {
            Some((
                r.pending_version.clone()?,
                r.pending_permissions()?,
                r.pending_permissions_hash.clone()?,
            ))
        });
        let Some((version, permissions, hash)) = pending else {
            let message = format!("{key} has no version waiting for approval");
            return Ok(report.failure(console, ErrorCode::new("not_found"), &message, Value::Null));
        };
        // WHY: what a service provides (taking payments, quoting deliveries) is approved with its permissions.
        let provides = match find_service(&key).await? {
            Some(row) if group == ExtensionGroup::Plugins => capabilities_of(row.pending_manifest.as_deref()),
            _ => Vec::new(),
        };
        let listed = |names: &[String], none: &str| {
            if names.is_empty() {
                none.to_string()
            } else {
                names.join(", ")
            }
        };
        let consequences = format!(
            "{key} {version} asks for: {}; provides: {}; external addresses: {}.",
            listed(permissions.names(), "nothing"),
            listed(&provides, "nothing"),
            listed(permissions.origins(), "none"),
        );
        if let Gate::Stop(code) = confirm_or_refuse(console, report, QUESTION, &consequences, force).await? {
            return Ok(code);
        }
        match lifecycle().await?.approve(group, &key, &hash, &Actor::cli()).await {
            Ok(active) => Ok(
                report.success(console, json!({ "key": key, "version": active.as_str() }), |console| {
                    console.success(format!("{key} {} is running.", active.as_str()))
                }),
            ),
            Err(error) => fail(console, report, error),
        }
    })
    .await
}

/// Which simple lifecycle action a command runs.
#[derive(Debug, Clone, Copy)]
enum Simple {
    Enable,
    Disable,
    Rollback,
    Uninstall,
    Forget,
    Purge,
    Reject,
}

impl Simple {
    /// Whether the action destroys something and so asks first (US-CLI-002: switching or rolling back does not).
    fn destructive(self) -> bool {
        matches!(self, Self::Uninstall | Self::Forget | Self::Purge | Self::Reject)
    }

    /// What the gate tells the operator before a destructive action.
    fn consequence(self, key: &str) -> String {
        match self {
            // WHY: not destructive, so never shown (see `destructive`).
            Self::Enable | Self::Disable | Self::Rollback => String::new(),
            Self::Uninstall => format!("This removes {key} and its files; its settings are kept."),
            Self::Forget => format!("This removes the registration of {key}, whose files are missing."),
            Self::Purge => format!("This deletes the files of {key}, which is not installed. It cannot be undone."),
            Self::Reject => format!("This discards the version of {key} waiting for approval."),
        }
    }
}

/// Runs a simple action after the gate.
async fn run_simple(
    console: &mut Console,
    report: &mut CommandReport,
    action: Simple,
    kind: &str,
    key: &str,
    store: Option<&str>,
    force: bool,
) -> laravel::Result<u8> {
    if let Some(code) = report.require(console, Precondition::Installed).await {
        return Ok(code);
    }
    let group = match group(console, report, kind) {
        Ok(group) => group,
        Err(code) => return Ok(code),
    };
    let store = match store.map(StoreId::parse) {
        Some(Ok(store)) => Some(store),
        Some(Err(_)) => {
            let message = "the store must be 0, 1 or a STO- identifier".to_string();
            return Ok(report.failure(
                console,
                ErrorCode::INVALID_INPUT,
                &message,
                json!({ "errors": { "store": [message] } }),
            ));
        }
        None => None,
    };
    if action.destructive()
        && let Gate::Stop(code) = confirm_or_refuse(console, report, QUESTION, &action.consequence(key), force).await?
    {
        return Ok(code);
    }
    let service = lifecycle().await?;
    let actor = Actor::cli();
    let result = match action {
        Simple::Enable => service.set_enabled(group, key, store.as_ref(), true, &actor).await,
        Simple::Disable => service.set_enabled(group, key, store.as_ref(), false, &actor).await,
        Simple::Rollback => service.rollback(group, key, &actor).await.map(|_| ()),
        Simple::Uninstall => service.uninstall(group, key, &actor).await,
        Simple::Forget => service.forget(group, key, &actor).await,
        Simple::Purge => service.purge(group, key, &actor).await,
        Simple::Reject => service.reject_pending(group, key, &actor).await,
    };
    match result {
        Ok(()) => Ok(report.success(
            console,
            json!({ "key": key, "action": format!("{action:?}").to_lowercase() }),
            |console| console.success("Done."),
        )),
        Err(error) => fail(console, report, error),
    }
}

/// Turn an extension on, globally or for one store.
#[command("gp247:ext-enable")]
pub async fn ext_enable(
    /// `plugin` or `template`.
    kind: String,
    /// Extension key.
    key: String,
    /// Store id (`STO-…`); the global switch when absent.
    #[arg(long)]
    store: Option<String>,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-enable", format);
    run_reported(console, &mut report, async |console, report| {
        run_simple(console, report, Simple::Enable, &kind, &key, store.as_deref(), false).await
    })
    .await
}

/// Turn an extension off, globally or for one store.
#[command("gp247:ext-disable")]
pub async fn ext_disable(
    /// `plugin` or `template`.
    kind: String,
    /// Extension key.
    key: String,
    /// Store id (`STO-…`); the global switch when absent.
    #[arg(long)]
    store: Option<String>,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-disable", format);
    run_reported(console, &mut report, async |console, report| {
        run_simple(console, report, Simple::Disable, &kind, &key, store.as_deref(), false).await
    })
    .await
}

/// Serve the previous version of an extension again.
#[command("gp247:ext-rollback")]
pub async fn ext_rollback(
    /// `plugin` or `template`.
    kind: String,
    /// Extension key.
    key: String,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-rollback", format);
    run_reported(console, &mut report, async |console, report| {
        run_simple(console, report, Simple::Rollback, &kind, &key, None, false).await
    })
    .await
}

/// Discard the version of an extension waiting for approval.
#[command("gp247:ext-reject")]
pub async fn ext_reject(
    /// `plugin` or `template`.
    kind: String,
    /// Extension key.
    key: String,
    /// Do not ask for confirmation (required with --json or without a terminal).
    #[arg(long)]
    force: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-reject", format);
    run_reported(console, &mut report, async |console, report| {
        run_simple(console, report, Simple::Reject, &kind, &key, None, force).await
    })
    .await
}

/// Remove an extension and its files; its settings are kept.
#[command("gp247:ext-uninstall")]
pub async fn ext_uninstall(
    /// `plugin` or `template`.
    kind: String,
    /// Extension key.
    key: String,
    /// Do not ask for confirmation (required with --json or without a terminal).
    #[arg(long)]
    force: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-uninstall", format);
    run_reported(console, &mut report, async |console, report| {
        run_simple(console, report, Simple::Uninstall, &kind, &key, None, force).await
    })
    .await
}

/// Remove the registration of an extension whose files are missing.
#[command("gp247:ext-forget")]
pub async fn ext_forget(
    /// `plugin` or `template`.
    kind: String,
    /// Extension key.
    key: String,
    /// Do not ask for confirmation (required with --json or without a terminal).
    #[arg(long)]
    force: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-forget", format);
    run_reported(console, &mut report, async |console, report| {
        run_simple(console, report, Simple::Forget, &kind, &key, None, force).await
    })
    .await
}

/// Delete the files of an extension that is not installed, or (`--staging`) interrupted installs.
#[command("gp247:ext-purge")]
pub async fn ext_purge(
    /// `plugin` or `template` (omit with --staging).
    kind: Option<String>,
    /// Extension key (omit with --staging).
    key: Option<String>,
    /// Delete staging leftovers older than one hour instead.
    #[arg(long)]
    staging: bool,
    /// Do not ask for confirmation (required with --json or without a terminal).
    #[arg(long)]
    force: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-purge", format);
    run_reported(console, &mut report, async |console, report| {
        if staging {
            let consequences = "This deletes interrupted installs left in staging for more than one hour.";
            if let Gate::Stop(code) = confirm_or_refuse(console, report, QUESTION, consequences, force).await? {
                return Ok(code);
            }
            return match lifecycle().await?.purge_staging().await {
                Ok(removed) => Ok(report.success(console, json!({ "removed": removed }), |console| {
                    console.success(format!("Removed {removed} staging director(ies)."));
                })),
                Err(error) => fail(console, report, error),
            };
        }
        let (Some(kind), Some(key)) = (kind.as_deref(), key.as_deref()) else {
            let message = "give <type> <key>, or --staging".to_string();
            return Ok(report.failure(
                console,
                ErrorCode::INVALID_INPUT,
                &message,
                json!({ "errors": { "key": [message] } }),
            ));
        };
        run_simple(console, report, Simple::Purge, kind, key, None, force).await
    })
    .await
}

/// Trust a publisher key (base64 text, or a `.public.json` file from gp247:ext-keygen).
#[command("gp247:ext-key-add")]
pub async fn ext_key_add(
    /// The public key, or the path of its file.
    public_key: String,
    /// Label shown on the trusted keys screen.
    #[arg(long)]
    label: String,
    /// Do not ask for confirmation (required with --json or without a terminal).
    #[arg(long)]
    force: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-key-add", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let path = PathBuf::from(&public_key);
        let text = if path.is_file() {
            match read_public_key_file(&path) {
                Ok(text) => text,
                Err(error) => {
                    let message = error.to_string();
                    return Ok(report.failure(
                        console,
                        ErrorCode::INVALID_INPUT,
                        &message,
                        json!({ "errors": { "public_key": [message] } }),
                    ));
                }
            }
        } else {
            public_key.clone()
        };
        let consequences = format!("Packages signed by this key ({label}) will be accepted.");
        if let Gate::Stop(code) = confirm_or_refuse(console, report, QUESTION, &consequences, force).await? {
            return Ok(code);
        }
        match lifecycle().await?.add_key(&text, &label, &Actor::cli()).await {
            Ok(id) => Ok(report.success(console, json!({ "id": id }), |console| {
                console.success(format!("Key {id} is trusted."));
            })),
            Err(error) => fail(console, report, error),
        }
    })
    .await
}

/// List the trusted publisher keys.
#[command("gp247:ext-key-list")]
pub async fn ext_key_list(#[command(flatten)] format: OutputFormat, console: &mut Console) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-key-list", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let keys = load_trusted_keys().await?;
        let data = json!({ "keys": keys.keys() });
        Ok(report.success(console, data, |console| {
            for key in keys.keys() {
                console.line(format!(
                    "{} {:<10} {}{}",
                    key.id,
                    format!("{:?}", key.source).to_lowercase(),
                    key.label,
                    if key.revoked { " (revoked)" } else { "" }
                ));
            }
        }))
    })
    .await
}

/// Stop trusting a publisher key.
#[command("gp247:ext-key-revoke")]
pub async fn ext_key_revoke(
    /// Key id (16 hex characters).
    id: String,
    /// Do not ask for confirmation (required with --json or without a terminal).
    #[arg(long)]
    force: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-key-revoke", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let consequences = format!("Packages signed by key {id} will no longer be accepted.");
        if let Gate::Stop(code) = confirm_or_refuse(console, report, QUESTION, &consequences, force).await? {
            return Ok(code);
        }
        match lifecycle().await?.revoke_key(&id, &Actor::cli()).await {
            Ok(()) => Ok(report.success(console, json!({ "id": id }), |console| {
                console.success(format!("Key {id} is revoked."));
            })),
            Err(error) => fail(console, report, error),
        }
    })
    .await
}

/// Create a publisher key pair (`<name>.secret.json` and `<name>.public.json`); never overwrites a file.
#[command("gp247:ext-keygen")]
pub async fn ext_keygen(
    /// Directory to write the two files into.
    dir: PathBuf,
    /// Base name of the files.
    #[arg(long, default_value = "gp247-publisher")]
    name: String,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-keygen", format);
    run_reported(console, &mut report, async |console, report| {
        let files = laravel::task::spawn_blocking(move || write_key_pair(&dir, &name))
            .await
            .map_err(laravel::Error::from)?;
        match files {
            Ok(files) => {
                let data = json!({
                    "key_id": files.key_id,
                    "secret": files.secret.display().to_string(),
                    "public": files.public.display().to_string(),
                    "public_key": files.public_key,
                });
                Ok(report.success(console, data, |console| {
                    console.success(format!("Key {} written.", files.key_id));
                    console.line(format!("secret (keep private): {}", files.secret.display()));
                    console.line(format!("public: {}", files.public.display()));
                }))
            }
            Err(error) => Ok(report.failure(
                console,
                ErrorCode::new("keygen_failed"),
                &error.to_string(),
                Value::Null,
            )),
        }
    })
    .await
}

/// Sign a package directory: writes its `checksums.json` and `signature`.
#[command("gp247:ext-sign")]
pub async fn ext_sign(
    /// Package directory.
    dir: PathBuf,
    /// Secret key file written by gp247:ext-keygen.
    #[arg(long)]
    key: PathBuf,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:ext-sign", format);
    run_reported(console, &mut report, async |console, report| {
        let signed = laravel::task::spawn_blocking(move || {
            let secret = read_secret_key_file(&key)?;
            sign_directory(&dir, &secret)
        })
        .await
        .map_err(laravel::Error::from)?;
        match signed {
            Ok(signed) => {
                let data = json!({ "key_id": signed.key_id, "checksum": signed.checksum, "files": signed.files });
                Ok(report.success(console, data, |console| {
                    console.success(format!("Signed {} file(s) with key {}.", signed.files, signed.key_id));
                }))
            }
            Err(error) => Ok(report.failure(console, ErrorCode::new("sign_failed"), &error.to_string(), Value::Null)),
        }
    })
    .await
}
