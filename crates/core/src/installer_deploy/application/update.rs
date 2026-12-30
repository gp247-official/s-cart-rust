//! Brings an installed site to the version of this binary: pending migrations, the labels, settings and permissions it
//! adds, the data version of bundled plugins, then a restart signal for the queue workers.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-adr ADR-installer-deploy-in-process-migration-lock
// @aidlc-adr ADR-installer-deploy-destructive-migration-gate

use std::time::Duration;

use laravel::event::Event;
use serde::Serialize;

use super::breaking::{BreakingMigration, BreakingMigrations};
use super::install::Refused;
use super::migrator::{InstallationLock, run_pending_migrations};
use super::refresh::refresh_shared_caches;
use super::steps::{InstallContext, InstallSteps, StepReport};
use crate::plugin_manager::application::lifecycle::ExtensionLifecycle;
use crate::system_cli::{InstallProbe, InstallState};

/// Cache key `queue:restart` writes (private in laravel-rust 0.3.0; a Feature-Test compares it with the real command,
/// so a framework upgrade that renames it is noticed).
pub const QUEUE_RESTART_KEY: &str = "laravel:queue-restart";
/// How long the restart signal is kept, as the framework does.
const QUEUE_RESTART_TTL: Duration = Duration::from_secs(10 * 365 * 24 * 60 * 60);

/// The site is about to be updated. A listener that fails stops the update before anything changed (a backup).
///
/// AI-DLC: unit installer-deploy · story US-CLI-upgrade-migration-delivery
#[derive(Debug, Clone, PartialEq, Eq, Event)]
pub struct SiteUpdating {
    /// Number of migrations that will run.
    pub pending_migrations: usize,
}

/// A bundled plugin whose data version changed (`data.extensions[]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExtensionVersion {
    /// Plugin key.
    pub key: String,
    /// Data version before.
    pub from: String,
    /// Data version now.
    pub to: String,
}

/// What an update did; every list is empty when the site was up to date.
///
/// AI-DLC: unit installer-deploy · story US-CLI-upgrade-migration-delivery
#[derive(Debug, Clone, Serialize)]
pub struct UpdateOutcome {
    /// Migrations that ran.
    pub migrations: Vec<String>,
    /// Rows each step added; steps that added nothing are left out.
    pub steps: Vec<StepReport>,
    /// Bundled plugins whose data version changed.
    pub extensions: Vec<ExtensionVersion>,
    /// Whether the queue workers were told to restart.
    #[serde(skip)]
    pub workers_signalled: bool,
}

/// What the next update will run.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePlan {
    /// Pending migrations, in the order they run.
    pub migrations: Vec<String>,
    /// Those that lose data or that the version before cannot live with.
    pub breaking: Vec<BreakingMigration>,
}

impl UpdatePlan {
    /// Reads the plan; writes nothing.
    ///
    /// # Errors
    ///
    /// Database or container failures.
    ///
    /// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
    pub async fn read() -> laravel::Result<Self> {
        let migrations = InstallProbe::pending_migration_names().await?;
        let breaking = laravel::resolve::<BreakingMigrations>().await?.among(&migrations);
        Ok(Self { migrations, breaking })
    }

    /// Whether the update may run: a breaking migration needs a backup somebody vouches for (`backup_confirmed`).
    pub fn allows(&self, backup_confirmed: bool) -> bool {
        backup_confirmed || self.breaking.is_empty()
    }
}

/// Updates the installed site. Never asks, never touches accounts, and can be repeated.
///
/// Parameters: `backup_confirmed` — whether the person who updates has a backup; without it an update that would lose data
/// stops before anything changes.
///
/// # Errors
///
/// The outer error reports database failures; the inner one why the update stopped.
///
/// AI-DLC: unit installer-deploy · story US-CLI-upgrade-migration-delivery
pub async fn update(
    steps: &InstallSteps,
    context: &InstallContext,
    backup_confirmed: bool,
) -> laravel::Result<Result<UpdateOutcome, Refused>> {
    let Some(lock) = InstallationLock::acquire().await? else {
        return Ok(Err(Refused::Busy));
    };
    let outcome = update_locked(steps, context, backup_confirmed).await;
    lock.release().await;
    outcome
}

/// [`update`] while the lock is held.
async fn update_locked(
    steps: &InstallSteps,
    context: &InstallContext,
    backup_confirmed: bool,
) -> laravel::Result<Result<UpdateOutcome, Refused>> {
    if InstallProbe::state().await? != InstallState::Installed {
        return Ok(Err(Refused::NotInstalled));
    }
    let plan = UpdatePlan::read().await?;
    if !plan.allows(backup_confirmed) {
        return Ok(Err(Refused::BackupRequired(plan)));
    }
    let pending_migrations = plan.migrations.len();
    if let Err(error) = (SiteUpdating { pending_migrations }).dispatch().await {
        return Ok(Err(Refused::BeforeChange(error)));
    }
    let migrations = match run_pending_migrations().await {
        Ok(migrations) => migrations,
        Err(failed) => return Ok(Err(Refused::Migration(failed))),
    };
    let reports = match steps.run(context, true).await {
        Ok(reports) => reports,
        Err(failed) => return Ok(Err(Refused::Step(failed))),
    };
    let extensions = laravel::resolve::<ExtensionLifecycle>()
        .await?
        .record_bundled_versions()
        .await?
        .into_iter()
        .map(|(key, from, to)| ExtensionVersion { key, from, to })
        .collect();
    refresh_shared_caches().await;
    steps.refresh(true).await;
    let workers_signalled = restart_workers().await;
    tracing::info!(migrations = migrations.len(), "site updated");
    Ok(Ok(UpdateOutcome {
        migrations,
        steps: reports.into_iter().filter(|step| step.added > 0).collect(),
        extensions,
        workers_signalled,
    }))
}

/// Tells queue workers to finish their job and stop, so their supervisor starts them on the new version.
async fn restart_workers() -> bool {
    let signal = laravel::str::uuid7().to_string();
    match laravel::cache::put(QUEUE_RESTART_KEY, signal, QUEUE_RESTART_TTL).await {
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(error = %format!("{error:#}"), "queue workers not told to restart");
            false
        }
    }
}
