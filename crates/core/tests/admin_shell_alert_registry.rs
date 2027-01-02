//! Feature-Test: a check is registered once and shows in the admin area and in the doctor alike, and listeners hear once
//! that it became critical.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-alert-check-registry
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks
// @aidlc-adr ADR-system-cli-health-check-registry

mod support;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use gp247_core::admin_shell::application::system_alerts::{AlertBecameCritical, recheck};
use gp247_core::admin_shell::domain::system_alert::AlertLevel;
use gp247_core::system_cli::HealthChecks;
use gp247_core::system_cli::application::doctor::run_doctor;
use gp247_core::system_cli::domain::health::DoctorStatus;
use gp247_core::testing::assert_test_database;
use laravel::container::Registrar;
use laravel::event::{self, Event};
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use support::alerts::{Boiler, found, set_boiler, with_boiler};

/// Whether the listener refuses, and the texts it heard. One test runs per process.
static DEAF: AtomicBool = AtomicBool::new(false);
static HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A crate listening for critical alerts.
struct ListenerProvider;

impl ServiceProvider for ListenerProvider {
    /// Registers the listener.
    fn register(&self, app: &mut Registrar) {
        app.events().listen(async |event: Event<AlertBecameCritical>| {
            if event.check != "test_boiler" {
                return Ok(());
            }
            if DEAF.load(Ordering::SeqCst) {
                return Err(laravel::Error::msg("the queue is down"));
            }
            HEARD.lock().expect("heard").push(format!("{event:?}"));
            Ok(())
        });
    }
}

/// Test application with the boiler check and the listener.
fn with_listener() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(support::alerts::BoilerProvider);
            providers.add(ListenerProvider);
        })
        .create()
}

/// An alert nobody could be told of is told with the next check; the items stay behind, for they may repeat what a
/// stranger typed.
#[laravel::test(app = with_listener)]
async fn an_alert_nobody_heard_is_told_again(_app: Application) {
    assert_test_database().await;
    let heard = || HEARD.lock().expect("heard").clone();
    set_boiler(Boiler::Leaking);
    DEAF.store(true, Ordering::SeqCst);
    assert_eq!(found("test_boiler").await.level, AlertLevel::Critical);
    assert!(heard().is_empty());
    DEAF.store(false, Ordering::SeqCst);
    found("test_boiler").await;
    found("test_boiler").await;
    assert_eq!(heard().len(), 1);
    assert!(heard()[0].contains("the boiler leaks") && !heard()[0].contains("valve 7"));
}

/// Every alert has its line in the doctor's report, and what is urgent in one warns in the other.
#[laravel::test(app = with_boiler)]
async fn the_admin_area_and_the_doctor_say_the_same(_app: Application) {
    assert_test_database().await;
    set_boiler(Boiler::Leaking);
    let alerts = recheck().await.unwrap();
    let doctor = run_doctor(&laravel::resolve::<HealthChecks>().await.unwrap()).await;
    // WHY without numbers: both look for themselves, and the space left on a disk in use changes in between.
    let words = |detail: &str| detail.replace(|c: char| c.is_ascii_digit(), "");
    for alert in alerts.iter().filter(|alert| alert.level != AlertLevel::Unchecked) {
        let row = doctor
            .rows()
            .iter()
            .find(|row| row.name == alert.name)
            .unwrap_or_else(|| panic!("the doctor does not know {}", alert.name));
        let urgent = matches!(alert.level, AlertLevel::Critical | AlertLevel::Warning);
        assert_eq!(row.status == DoctorStatus::Warn, urgent, "{}", alert.name);
        assert_eq!(words(&row.detail), words(&alert.detail));
    }
    assert!(alerts.iter().any(|alert| alert.name == "test_boiler"));
}

/// Becoming critical is told once, however often it is checked, and again only after it was better in between.
#[laravel::test(app = with_boiler)]
async fn becoming_critical_is_told_once(_app: Application) {
    assert_test_database().await;
    let events = event::fake();
    let told = |times: usize| {
        let counted = AtomicUsize::new(0);
        events.assert_not_dispatched_where::<AlertBecameCritical>(|event| {
            counted.fetch_add(usize::from(event.check == "test_boiler"), Ordering::SeqCst);
            false
        });
        assert_eq!(counted.load(Ordering::SeqCst), times);
    };
    found("test_boiler").await;
    told(0);
    set_boiler(Boiler::Leaking);
    for _ in 0..3 {
        assert_eq!(found("test_boiler").await.level, AlertLevel::Critical);
    }
    told(1);
    set_boiler(Boiler::Broken);
    found("test_boiler").await;
    set_boiler(Boiler::Leaking);
    found("test_boiler").await;
    told(1);
    set_boiler(Boiler::Fine);
    found("test_boiler").await;
    set_boiler(Boiler::Leaking);
    found("test_boiler").await;
    told(2);
}
