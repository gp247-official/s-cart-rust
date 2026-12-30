//! Registry of health checks: any crate or plugin adds checks from its provider's `config` hook; the
//! doctor (and later the admin alert block) runs them.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-doctor-registered-checks
// @aidlc-adr ADR-system-cli-health-check-registry

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use laravel::config::Config;

use super::precondition::Precondition;
use crate::system_cli::domain::health::{AlertFix, HealthReport};

/// Future a check returns.
pub type CheckFuture<'a> = Pin<Box<dyn Future<Output = laravel::Result<HealthReport>> + Send + 'a>>;

/// How long the admin area shows a result unless the check says otherwise.
const DEFAULT_CACHE: Duration = Duration::from_secs(600);

/// One health check.
///
/// ```ignore
/// struct QueueBacklog;
///
/// impl HealthCheck for QueueBacklog {
///     fn name(&self) -> &'static str { "queue_backlog" }
///     fn run(&self) -> CheckFuture<'_> {
///         Box::pin(async { Ok(HealthReport::new(HealthLevel::Ok, "no backlog")) })
///     }
/// }
///
/// fn config(&self, config: &mut Config, _env: &Env) {
///     health_checks(config).add(Arc::new(QueueBacklog));
/// }
/// ```
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-registered-checks
pub trait HealthCheck: Send + Sync + 'static {
    /// Unique snake_case name, printed as the doctor line.
    fn name(&self) -> &'static str;

    /// What the check needs; it is skipped when that does not hold. Defaults to an installed site.
    fn needs(&self) -> Precondition {
        Precondition::Installed
    }

    /// How long the admin area shows a result before the check runs again. Ask for an hour or so when the check reads
    /// many files or rows: the scheduled refresh then leaves it alone in between.
    fn cache_for(&self) -> Duration {
        DEFAULT_CACHE
    }

    /// The admin screen where a problem is fixed, when there is one.
    fn fix(&self) -> Option<AlertFix> {
        None
    }

    /// Runs the check; keep it short and bound any network or database wait. The admin area shows the text
    /// `admin.alerts.<name>` (`…_ok` when there is nothing to do, `:count` items) unless the report brings its own;
    /// without a translation it shows the report's explanation.
    fn run(&self) -> CheckFuture<'_>;
}

/// Checks declared so far, kept in the application's configuration until the core locks them.
#[derive(Clone, Default)]
struct HealthCheckSlots(HealthCheckBuilder);

/// Collects checks before the application starts.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-registered-checks
#[derive(Clone, Default)]
pub struct HealthCheckBuilder {
    checks: Vec<Arc<dyn HealthCheck>>,
}

impl HealthCheckBuilder {
    /// Adds `check`; a name used twice stops the application at start.
    pub fn add(&mut self, check: Arc<dyn HealthCheck>) -> &mut Self {
        self.checks.push(check);
        self
    }

    /// The locked list, in registration order.
    ///
    /// # Errors
    ///
    /// Every name registered more than once.
    pub fn lock(self) -> Result<HealthChecks, Vec<String>> {
        let mut seen = BTreeSet::new();
        let duplicates: BTreeSet<String> = self
            .checks
            .iter()
            .map(|check| check.name())
            .filter(|name| !seen.insert(*name))
            .map(str::to_string)
            .collect();
        if duplicates.is_empty() {
            Ok(HealthChecks(Arc::new(self.checks)))
        } else {
            Err(duplicates.into_iter().collect())
        }
    }
}

/// Builder of the health checks of the application being configured; call it from a provider's `config`
/// hook.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-registered-checks
pub fn health_checks(config: &mut Config) -> &mut HealthCheckBuilder {
    if config.get::<HealthCheckSlots>().is_none() {
        config.set(HealthCheckSlots::default());
    }
    &mut config
        .get_mut::<HealthCheckSlots>()
        .expect("health check slots were inserted just above")
        .0
}

/// Locks the checks declared in `config`.
///
/// # Errors
///
/// Names registered more than once.
pub fn lock_health_checks(config: &Config) -> Result<HealthChecks, Vec<String>> {
    config
        .get::<HealthCheckSlots>()
        .map(|slots| slots.0.clone())
        .unwrap_or_default()
        .lock()
}

/// Locked checks, registered as an instance by the core provider.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-registered-checks
#[derive(Clone, Default)]
pub struct HealthChecks(Arc<Vec<Arc<dyn HealthCheck>>>);

impl HealthChecks {
    /// Checks in registration order.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<dyn HealthCheck>> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system_cli::domain::health::HealthLevel;

    struct Named(&'static str);

    impl HealthCheck for Named {
        fn name(&self) -> &'static str {
            self.0
        }

        fn run(&self) -> CheckFuture<'_> {
            Box::pin(async { Ok(HealthReport::new(HealthLevel::Ok, "fine")) })
        }
    }

    #[test]
    fn checks_keep_their_registration_order() {
        let mut config = Config::default();
        health_checks(&mut config)
            .add(Arc::new(Named("b")))
            .add(Arc::new(Named("a")));
        let names: Vec<_> = lock_health_checks(&config)
            .map(|checks| checks.iter().map(|check| check.name()).collect())
            .unwrap_or_default();
        assert_eq!(names, ["b", "a"]);
    }

    #[test]
    fn a_name_registered_twice_is_refused() {
        let mut config = Config::default();
        health_checks(&mut config).add(Arc::new(Named("dup")));
        health_checks(&mut config)
            .add(Arc::new(Named("dup")))
            .add(Arc::new(Named("ok")));
        assert_eq!(lock_health_checks(&config).err(), Some(vec!["dup".to_string()]));
    }

    #[test]
    fn no_registration_gives_an_empty_list() {
        let checks = lock_health_checks(&Config::default()).ok().unwrap_or_default();
        assert_eq!(checks.iter().count(), 0);
        assert_eq!(Named("x").needs(), Precondition::Installed);
    }
}
