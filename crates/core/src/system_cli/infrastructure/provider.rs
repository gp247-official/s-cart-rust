//! Wiring of `system-cli` into the core provider: the core's health checks and the registry lock.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-doctor-registered-checks
// @aidlc-adr ADR-system-cli-health-check-registry

use std::sync::Arc;

use laravel::config::Config;
use laravel::container::{Container, Registrar};

use crate::system_cli::application::core_checks::{AppDebugCheck, CacheStoreCheck};
use crate::system_cli::application::health_checks::{health_checks, lock_health_checks};
use crate::system_cli::application::mail_check::MailDeliveryCheck;

/// Why the application refused to start: two crates registered health checks with the same name.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-registered-checks
#[derive(Debug, thiserror::Error)]
#[error("health checks are registered twice: {0}")]
pub struct DuplicateHealthChecks(String);

/// Outcome of locking the checks, checked in `boot` (registration cannot fail).
struct HealthCheckLockOutcome(Option<String>);

/// Registers the core's checks; runs in the core provider's `config` hook.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-cache-store
pub fn configure(config: &mut Config) {
    health_checks(config)
        .add(Arc::new(CacheStoreCheck))
        .add(Arc::new(AppDebugCheck))
        .add(Arc::new(MailDeliveryCheck));
}

/// Locks every crate's checks and registers them.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-registered-checks
pub fn register(app: &mut Registrar) {
    match lock_health_checks(app.config()) {
        Ok(checks) => {
            app.instance(checks);
            app.instance(HealthCheckLockOutcome(None));
        }
        Err(names) => {
            let names = names.join(", ");
            tracing::error!(%names, "health checks are registered twice; the application will not start");
            app.instance(HealthCheckLockOutcome(Some(names)));
        }
    }
}

/// Stops the application when two checks share a name.
///
/// # Errors
///
/// [`DuplicateHealthChecks`] naming them.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-registered-checks
pub async fn boot(app: &Container) -> laravel::Result<()> {
    match &app.resolve::<HealthCheckLockOutcome>().await?.0 {
        Some(names) => Err(DuplicateHealthChecks(names.clone()).into()),
        None => Ok(()),
    }
}
