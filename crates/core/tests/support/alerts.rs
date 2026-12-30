//! Health checks of a crate whose findings a test chooses.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-story US-admin-shell-alert-check-registry

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::time::Duration;

use gp247_core::admin_shell::application::system_alerts::recheck;
use gp247_core::admin_shell::domain::system_alert::Finding;
use gp247_core::system_cli::domain::health::AlertFix;
use gp247_core::system_cli::{CheckFuture, HealthCheck, HealthLevel, HealthReport, health_checks};
use laravel::config::{Config, Env};
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;

/// Path of the page.
pub const ALERTS: &str = "/gp247_admin/system_alerts";

/// What the boiler check answers: see [`set_boiler`]. One test runs per process.
static BOILER: AtomicU8 = AtomicU8::new(0);
/// How often the boiler check ran.
static RUNS: AtomicUsize = AtomicUsize::new(0);

/// Answers of the boiler check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Boiler {
    /// Nothing to do.
    Fine = 0,
    /// Critical.
    Leaking = 1,
    /// The check itself fails.
    Broken = 2,
    /// The check never answers.
    Hanging = 3,
    /// Nothing to do, told after a while.
    Slow = 4,
}

/// Chooses the answer from now on.
pub fn set_boiler(answer: Boiler) {
    BOILER.store(answer as u8, Ordering::SeqCst);
}

/// How often the boiler check ran.
pub fn boiler_runs() -> usize {
    RUNS.load(Ordering::SeqCst)
}

/// A check without any text or link for the admin area.
struct BoilerCheck;

impl HealthCheck for BoilerCheck {
    fn name(&self) -> &'static str {
        "test_boiler"
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "config",
            label: "admin.cfg_title",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            RUNS.fetch_add(1, Ordering::SeqCst);
            match BOILER.load(Ordering::SeqCst) {
                1 => {
                    Ok(HealthReport::new(HealthLevel::Critical, "the boiler leaks").with_items(vec!["valve 7".into()]))
                }
                2 => Err(laravel::Error::msg("secret-of-the-boiler")),
                3 => {
                    tokio::time::sleep(Duration::from_secs(120)).await;
                    Ok(HealthReport::new(HealthLevel::Ok, "too late"))
                }
                4 => {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    Ok(HealthReport::new(HealthLevel::Ok, "the boiler is fine"))
                }
                _ => Ok(HealthReport::new(HealthLevel::Ok, "the boiler is fine")),
            }
        })
    }
}

/// The crate registering the check.
pub struct BoilerProvider;

impl ServiceProvider for BoilerProvider {
    /// Registers the check.
    fn config(&self, config: &mut Config, _env: &Env) {
        health_checks(config).add(Arc::new(BoilerCheck));
    }
}

/// Test application with the boiler check.
pub fn with_boiler() -> Application {
    super::configure()
        .with_providers(|providers| {
            providers.add(BoilerProvider);
        })
        .create()
}

/// Runs every check now and returns what check `name` found.
pub async fn found(name: &str) -> Finding {
    recheck()
        .await
        .expect("run the checks")
        .into_iter()
        .find(|finding| finding.name == name)
        .unwrap_or_else(|| panic!("no check {name}"))
}
