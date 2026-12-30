//! Wiring of `installer-deploy` into the core provider.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-installer-deploy-docker-compose-stack
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-adr ADR-installer-deploy-install-step-registry
// @aidlc-adr ADR-installer-deploy-destructive-migration-gate

use std::sync::Arc;

use laravel::config::Config;
use laravel::container::{Container, Registrar};
use laravel::db::Migrations;

use super::checks::{CacheConnectionCheck, ContentCacheCheck, ProcessCheck, SettingCheck};
use super::gate::InstallGate;
use crate::installer_deploy::application::breaking::BreakingMigrations;
use crate::installer_deploy::application::core_steps;
use crate::installer_deploy::application::heartbeat::run_heartbeat;
use crate::installer_deploy::application::steps::{install_steps, lock_install_steps};
use crate::installer_deploy::domain::heartbeat::Process;
use crate::system_cli::application::precondition::migration_names;
use crate::system_cli::health_checks;

/// Name of the scheduled heartbeat.
pub const HEARTBEAT_TASK: &str = "gp247-heartbeat";

/// Why the application refused to start: two crates registered install steps with the same name.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
#[derive(Debug, thiserror::Error)]
#[error("install steps are registered twice: {0}")]
pub struct DuplicateInstallSteps(String);

/// Why the application refused to start: a migration declared as breaking does not exist, or is declared twice.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
#[derive(Debug, thiserror::Error)]
#[error("declared as breaking, but unknown or declared twice: {0}")]
pub struct UnknownBreakingMigrations(String);

/// Outcome of locking the steps, checked in `boot` (registration cannot fail).
struct InstallStepLockOutcome(Option<String>);

/// Declares the core's install steps and health checks; runs in the core provider's `config` hook.
pub fn configure(config: &mut Config) {
    core_steps::declare(install_steps(config));
    let checks = health_checks(config);
    for check in SettingCheck::ALL {
        checks.add(Arc::new(check));
    }
    checks
        .add(Arc::new(CacheConnectionCheck))
        .add(Arc::new(ContentCacheCheck))
        .add(Arc::new(ProcessCheck(Process::Worker)))
        .add(Arc::new(ProcessCheck(Process::Scheduler)));
}

/// Locks every crate's steps, registers the notice's memory and schedules the heartbeat.
pub fn register(app: &mut Registrar) {
    let outcome = match lock_install_steps(app.config()) {
        Ok(steps) => {
            app.instance(steps);
            None
        }
        Err(names) => {
            let names = names.join(", ");
            tracing::error!(%names, "install steps are registered twice; the application will not start");
            Some(names)
        }
    };
    app.instance(InstallStepLockOutcome(outcome));
    app.instance(BreakingMigrations::declared(app.config()));
    app.instance(InstallGate::default());
    // WHY on every runner: the heartbeat says that this very scheduler runs.
    app.schedule()
        .call(|| async {
            if let Err(error) = run_heartbeat().await {
                tracing::warn!(error = %format!("{error:#}"), "heartbeat not recorded");
            }
        })
        .name(HEARTBEAT_TASK)
        .every_minute();
}

/// Stops the application when two steps share a name, or a migration declared as breaking does not exist.
///
/// # Errors
///
/// [`DuplicateInstallSteps`] or [`UnknownBreakingMigrations`] naming them.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub async fn boot(app: &Container) -> laravel::Result<()> {
    if let Some(names) = &app.resolve::<InstallStepLockOutcome>().await?.0 {
        return Err(DuplicateInstallSteps(names.clone()).into());
    }
    let migrations = app.resolve::<Migrations>().await?;
    let mistakes = app
        .resolve::<BreakingMigrations>()
        .await?
        .mistakes(&migration_names(&migrations));
    if mistakes.is_empty() {
        Ok(())
    } else {
        Err(UnknownBreakingMigrations(mistakes.join(", ")).into())
    }
}
