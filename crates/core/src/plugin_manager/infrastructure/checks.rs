//! Health checks of the extension manager for `gp247:doctor`: storage writable, running versions intact, no
//! orphan record, no staging leftover.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-story US-PLG-orphan-forget-registration
// @aidlc-adr ADR-plugin-manager-package-signature-checksum
// @aidlc-adr ADR-system-cli-health-check-registry

use crate::system_cli::domain::health::AlertFix;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::plugin_manager::application::active::{flags_without_source, packages_replaced};
use crate::plugin_manager::application::kinds::version_dir;
use crate::plugin_manager::application::lifecycle::{ExtensionLifecycle, leftover_staging};
use crate::plugin_manager::application::lifecycle_support::orphan_notice;
use crate::plugin_manager::application::marketplace::licenses;
use crate::plugin_manager::application::records::{all_flags, all_records};
use crate::plugin_manager::application::sandbox::partials::compile_partials;
use crate::plugin_manager::application::sandbox::pool::{SandboxError, SandboxPool};
use crate::plugin_manager::application::service_records::all_services;
use crate::plugin_manager::application::trusted_keys::load_trusted_keys;
use crate::plugin_manager::application::verifier::still_intact;
use crate::plugin_manager::domain::circuit::Circuit;
use crate::plugin_manager::domain::presence::Presence;
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use crate::system_cli::{CheckFuture, HealthCheck, HealthLevel, HealthReport, Precondition};

/// The lifecycle service, resolved when a check runs.
async fn lifecycle() -> laravel::Result<laravel::container::Inject<ExtensionLifecycle>> {
    laravel::resolve::<ExtensionLifecycle>().await
}

/// Whether a file can be created and removed in `dir` (created when missing).
fn writable(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".gp247-probe-{}", laravel::str::random(12)));
    let written = fs::write(&probe, b"probe").is_ok();
    // WHY ignored: the probe is ours and empty; a failed removal leaves a harmless dot file.
    let _ = fs::remove_file(&probe);
    written
}

/// `extension_storage_writable`: every version store and the staging directory accept new files.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub struct StorageWritableCheck;

impl HealthCheck for StorageWritableCheck {
    fn name(&self) -> &'static str {
        "extension_storage_writable"
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let service = lifecycle().await?;
            let mut dirs: Vec<PathBuf> = service
                .active()
                .kinds()
                .all()
                .iter()
                .map(|kind| kind.storage().to_path_buf())
                .collect();
            dirs.push(service.config().staging_dir());
            let blocked: Vec<String> = laravel::task::spawn_blocking(move || {
                dirs.iter()
                    .filter(|dir| !writable(dir))
                    .map(|dir| dir.display().to_string())
                    .collect()
            })
            .await
            .map_err(laravel::Error::from)?;
            Ok(if blocked.is_empty() {
                HealthReport::new(HealthLevel::Ok, "extension directories are writable")
            } else {
                HealthReport::new(
                    HealthLevel::Critical,
                    format!("extensions cannot be installed; not writable: {}", blocked.join(", ")),
                )
            })
        })
    }
}

/// `extension_integrity`: every running version still matches its signed checksums (files are hashed again) and
/// its signing key is still trusted. External services have no files here and are left out.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub struct IntegrityCheck;

impl HealthCheck for IntegrityCheck {
    fn name(&self) -> &'static str {
        "extension_integrity"
    }

    /// It reads every file of the running extensions.
    fn cache_for(&self) -> Duration {
        Duration::from_secs(3600)
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "extension",
            label: "admin.alerts.fix_plugins",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let service = lifecycle().await?;
            let keys = load_trusted_keys().await?;
            let mut targets = Vec::new();
            let mut altered = Vec::new();
            for record in all_records().await? {
                // WHY: an external service runs elsewhere; this site keeps no file or signature of it to compare.
                if record.tier() == Some(Tier::Service) {
                    continue;
                }
                let name = format!("{}/{}", record.group, record.key);
                let (Some(version), Some(checksum)) = (record.active(), record.checksum.clone()) else {
                    continue;
                };
                let dir = record
                    .group()
                    .zip(record.tier())
                    .and_then(|(group, tier)| service.active().kinds().get(group, tier).cloned())
                    .and_then(|kind| version_dir(kind.storage(), &record.key, &version));
                let untrusted = record
                    .key_id
                    .as_deref()
                    .is_none_or(|id| keys.find(id).is_none_or(|key| key.revoked));
                match dir {
                    Some(dir) if !untrusted => targets.push((name, dir, checksum)),
                    _ if untrusted => altered.push(format!("{name} (key {})", record.key_id.as_deref().unwrap_or("?"))),
                    _ => altered.push(name),
                }
            }
            let changed: Vec<String> = laravel::task::spawn_blocking(move || {
                targets
                    .into_iter()
                    .filter(|(_, dir, checksum)| !still_intact(dir, checksum).unwrap_or(false))
                    .map(|(name, _, _)| name)
                    .collect()
            })
            .await
            .map_err(laravel::Error::from)?;
            altered.extend(changed);
            Ok(if altered.is_empty() {
                HealthReport::new(HealthLevel::Ok, "running extensions are intact")
            } else {
                HealthReport::new(
                    HealthLevel::Critical,
                    format!(
                        "files changed, removed or signed by a key no longer trusted: {}; reinstall or roll back",
                        altered.join(", ")
                    ),
                )
            })
        })
    }
}

/// `extension_orphans`: records whose files are gone.
///
/// AI-DLC: unit plugin-manager · story US-PLG-orphan-forget-registration
pub struct OrphanCheck;

impl HealthCheck for OrphanCheck {
    fn name(&self) -> &'static str {
        "extension_orphans"
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "extension",
            label: "admin.alerts.fix_plugins",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let service = lifecycle().await?;
            let entries = crate::plugin_manager::application::catalog::catalog(service.active(), None).await?;
            let mut notices = Vec::new();
            for entry in entries.iter().filter(|e| e.presence == Some(Presence::Orphan)) {
                let Some(group) = ExtensionGroup::parse(&entry.group) else {
                    continue;
                };
                let storage = match Tier::parse(&entry.tier).and_then(|tier| service.active().kinds().get(group, tier))
                {
                    Some(kind) => kind.storage().to_path_buf(),
                    None => continue,
                };
                notices.push(orphan_notice(group, &entry.key, &storage).await);
            }
            let (records, flags) = (all_records().await?, all_flags().await?);
            for key in flags_without_source(service.active().bundled(), &records, &flags) {
                notices.push(format!("{key}: turned on but this build does not contain it"));
            }
            for key in packages_replaced(service.active().bundled(), &records) {
                notices.push(format!(
                    "{key}: this build brings a plugin of the same key; uninstall the package, then turn the plugin on"
                ));
            }
            Ok(if notices.is_empty() {
                HealthReport::new(HealthLevel::Ok, "no orphan extension")
            } else {
                HealthReport::new(
                    HealthLevel::Warning,
                    format!("registered without files: {}", notices.join("; ")),
                )
            })
        })
    }
}

/// `extension_staging_leftover`: packages left in staging by an interrupted install.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub struct StagingLeftoverCheck;

impl HealthCheck for StagingLeftoverCheck {
    fn name(&self) -> &'static str {
        "extension_staging_leftover"
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let root = lifecycle().await?.config().staging_dir();
            let count = laravel::task::spawn_blocking(move || leftover_staging(&root, false))
                .await
                .map_err(laravel::Error::from)?;
            Ok(if count == 0 {
                HealthReport::new(HealthLevel::Ok, "no staging leftover")
            } else {
                HealthReport::new(
                    HealthLevel::Info,
                    format!("{count} interrupted install(s) left in staging; run gp247:ext-purge --staging"),
                )
            })
        })
    }
}

/// `extension_services`: external services hidden after repeated failures (warning: their capabilities are
/// gone from checkout), services reporting a new manifest to review, services never checked for a while (the
/// scheduler does not run). The shared cache the failure counter needs is the `cache_store` line.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub struct ServiceHealthCheck;

impl HealthCheck for ServiceHealthCheck {
    fn name(&self) -> &'static str {
        "extension_services"
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "extension",
            label: "admin.alerts.fix_plugins",
        })
    }

    fn needs(&self) -> Precondition {
        Precondition::Installed
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let records = all_records().await?;
            let running: Vec<String> = records
                .iter()
                .filter(|r| r.tier() == Some(Tier::Service) && r.active().is_some())
                .map(|r| r.key.clone())
                .collect();
            if running.is_empty() {
                return Ok(HealthReport::new(HealthLevel::Ok, "no external service"));
            }
            let now = laravel::now().timestamp().as_second();
            let mut problems = Vec::new();
            for row in all_services().await?.iter().filter(|s| running.contains(&s.key)) {
                let active = records
                    .iter()
                    .find(|r| r.key == row.key)
                    .and_then(|r| r.active_version.clone());
                if row.circuit() == Circuit::Open {
                    problems.push(format!(
                        "{}: hidden after repeated failures ({})",
                        row.key,
                        row.last_error.as_deref().unwrap_or("-")
                    ));
                }
                if row.reported_version.is_some() && row.reported_version != active {
                    problems.push(format!("{}: reports a new manifest; refresh it to review", row.key));
                }
                let stale = row
                    .last_checked_at
                    .as_ref()
                    .is_none_or(|at| now - at.as_second() > STALE_HEALTH_SECS);
                if stale {
                    problems.push(format!(
                        "{}: no health check for over 5 minutes; is schedule:work running?",
                        row.key
                    ));
                }
            }
            Ok(if problems.is_empty() {
                HealthReport::new(
                    HealthLevel::Ok,
                    format!("{} external service(s) healthy", running.len()),
                )
            } else {
                HealthReport::new(HealthLevel::Warning, "external services need attention").with_items(problems)
            })
        })
    }
}

/// `template_sandbox`: a sandbox process starts and does a job. Without one, installed templates and the storefront
/// parts of declarative plugins are not shown and no such package can be installed.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
pub struct TemplateSandboxCheck;

impl HealthCheck for TemplateSandboxCheck {
    fn name(&self) -> &'static str {
        "template_sandbox"
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let pool = laravel::resolve::<SandboxPool>().await?;
            let sample = BTreeMap::from([("sample.html".to_string(), "{{ 1 + 1 }}".to_string())]);
            match compile_partials(&pool, &sample).await {
                Ok(_) => Ok(HealthReport::new(
                    HealthLevel::Ok,
                    "installed templates and plugins render in limited processes",
                )),
                // WHY an error and not a report: a busy site says nothing about the sandbox, the next run will.
                Err(SandboxError::Busy) => Err(laravel::Error::msg("the sandbox processes are busy")),
                Err(error) => Ok(HealthReport::new(
                    HealthLevel::Critical,
                    "installed templates and plugins are not shown and cannot be installed",
                )
                .with_items(vec![error.to_string()])),
            }
        })
    }
}

/// `extension_licenses`: per-plugin licenses the marketplace refused or found expired — a warning only, the
/// plugins keep running (ADR-plugin-manager-marketplace-license-and-updates §2).
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub struct LicenseCheck;

impl HealthCheck for LicenseCheck {
    fn name(&self) -> &'static str {
        "extension_licenses"
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "extension",
            label: "admin.alerts.fix_plugins",
        })
    }

    fn needs(&self) -> Precondition {
        Precondition::Installed
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let refused: Vec<String> = licenses()
                .await?
                .into_iter()
                .filter(|l| l.status.checked && !l.status.valid)
                .map(|l| format!("{}: {}", l.key, format!("{:?}", l.status.reason).to_lowercase()))
                .collect();
            Ok(if refused.is_empty() {
                HealthReport::new(HealthLevel::Ok, "no refused or expired license")
            } else {
                HealthReport::new(
                    HealthLevel::Warning,
                    "licenses refused or expired (plugins keep running)",
                )
                .with_items(refused)
            })
        })
    }
}

/// Seconds without a health check before the scheduler is suspected.
const STALE_HEALTH_SECS: i64 = 300;
