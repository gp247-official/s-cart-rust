//! Feature-Test: administrators — and nobody else — see what the health checks found, on a page, in a line of the
//! dashboard and as a number in the header; a check that fails or hangs harms neither the page nor the truth.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-story US-admin-shell-system-alerts-page
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

mod support;

use std::time::Instant;

use gp247_core::admin_shell::application::system_alerts::{alerts as known, recheck, refresh};
use gp247_core::admin_shell::infrastructure::alert_refresh::TASK;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::alerts::{ALERTS, Boiler, boiler_runs, set_boiler, with_boiler};
use support::operations::administrator;

const HOME: &str = "/gp247_admin";

/// The alert `key` of the page.
fn alert(page: &Value, key: &str) -> Value {
    page.as_array()
        .expect("alerts")
        .iter()
        .find(|alert| alert["key"] == key)
        .unwrap_or_else(|| panic!("no alert {key}"))
        .clone()
}

/// The alerts of the page as `user` sees it.
async fn alerts(app: &Application, user: &gp247_core::admin_shell::AdminUser) -> Value {
    let page = app.get(ALERTS).acting_as(user).await.assert_ok().assert_inertia();
    page.prop("alerts").cloned().expect("alerts")
}

/// The most urgent alert comes first, with its explanation, items and the screen where it is fixed.
#[laravel::test(app = with_boiler)]
async fn the_page_lists_alerts_by_urgency_with_their_way_out(app: Application) {
    let admin = administrator("owner").await;
    set_boiler(Boiler::Leaking);
    let page = app.get(ALERTS).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::system/SystemAlerts", env!("CARGO_MANIFEST_DIR"));
    let alerts = page.prop("alerts").cloned().unwrap();
    let boiler = alert(&alerts, "test_boiler");
    assert_eq!(
        (&boiler["level"], &boiler["message"]),
        (&json!("critical"), &json!("the boiler leaks"))
    );
    assert_eq!(
        (&boiler["items"], &boiler["fixUrl"]),
        (&json!(["valve 7"]), &json!("/gp247_admin/config"))
    );
    let order = ["critical", "warning", "info", "unchecked", "ok"];
    let ranks: Vec<usize> = alerts
        .as_array()
        .unwrap()
        .iter()
        .map(|alert| order.iter().position(|level| alert["level"] == *level).unwrap())
        .collect();
    assert!(ranks.is_sorted(), "{ranks:?}");
    let debug = alert(&alerts, "app_debug");
    assert!(
        debug["message"].as_str().unwrap().starts_with("Debug mode"),
        "translated: {debug}"
    );
}

/// What passed needs neither a link nor a technical explanation.
#[laravel::test(app = with_boiler)]
async fn a_passed_check_shows_its_text_alone(app: Application) {
    let admin = administrator("owner").await;
    let boiler = alert(&alerts(&app, &admin).await, "test_boiler");
    assert_eq!(
        (&boiler["level"], &boiler["fixUrl"], &boiler["detail"]),
        (&json!("ok"), &Value::Null, &Value::Null)
    );
}

/// Nobody but an administrator opens the page, starts the checks, or finds a trace of them elsewhere.
#[laravel::test(app = with_boiler)]
async fn only_administrators_see_any_of_it(app: Application) {
    let admin = administrator("owner").await;
    set_boiler(Boiler::Leaking);
    alerts(&app, &admin).await;
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "everything", "ANY::gp247_admin/*").await;
    let auditor = support::staff("auditor").await;
    support::grant_role(&auditor, "view.all").await;
    let runs = boiler_runs();
    for user in [&clerk, &auditor] {
        app.get(ALERTS).acting_as(user).await.assert_forbidden();
        app.post(format!("{ALERTS}/recheck"))
            .acting_as(user)
            .await
            .assert_forbidden();
        let home = app.get(HOME).acting_as(user).await;
        assert!(!home.text().contains("the boiler leaks"));
        if home.status() == 200 {
            let page = home.assert_inertia();
            page.equals("criticalAlerts", Value::Null);
            assert!(!format!("{:?}", page.prop("headerWidgets")).contains("AlertCount"));
            assert!(!format!("{:?}", page.prop("widgets")).contains("AlertSummary"));
        }
    }
    assert_eq!(boiler_runs(), runs, "they started a check");
}

/// The header reads the number last counted; opening pages runs no check.
#[laravel::test(app = with_boiler)]
async fn the_number_in_the_header_never_runs_a_check(app: Application) {
    let admin = administrator("owner").await;
    set_boiler(Boiler::Leaking);
    let page = app
        .get("/gp247_admin/server_info")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("criticalAlerts.count", Value::Null);
    assert_eq!(boiler_runs(), 0, "not counted yet, which is not the same as none");
    let critical = alerts(&app, &admin)
        .await
        .as_array()
        .unwrap()
        .iter()
        .filter(|alert| alert["level"] == "critical")
        .count();
    let page = app
        .get("/gp247_admin/server_info")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("criticalAlerts.count", critical);
    assert_eq!(boiler_runs(), 1);
}

/// A finding is kept for a while; "check again" looks again at once.
#[laravel::test(app = with_boiler)]
async fn checking_again_replaces_what_was_kept(app: Application) {
    let admin = administrator("owner").await;
    assert_eq!(alert(&alerts(&app, &admin).await, "test_boiler")["level"], "ok");
    set_boiler(Boiler::Leaking);
    assert_eq!(
        alert(&alerts(&app, &admin).await, "test_boiler")["level"],
        "ok",
        "still the kept finding"
    );
    app.post(format!("{ALERTS}/recheck"))
        .from(ALERTS)
        .acting_as(&admin)
        .await
        .assert_redirect_to(ALERTS);
    assert_eq!(alert(&alerts(&app, &admin).await, "test_boiler")["level"], "critical");
    app.travel(11.minutes());
    set_boiler(Boiler::Fine);
    assert_eq!(
        alert(&alerts(&app, &admin).await, "test_boiler")["level"],
        "ok",
        "kept ten minutes"
    );
}

/// A check that fails says so, never counts as passed, and its error stays in the log.
#[laravel::test(app = with_boiler)]
async fn a_check_that_fails_is_shown_as_not_checked(app: Application) {
    let admin = administrator("owner").await;
    set_boiler(Boiler::Broken);
    let response = app.get(ALERTS).acting_as(&admin).await;
    assert!(!response.text().contains("secret-of-the-boiler"));
    let page = response.assert_ok().assert_inertia();
    let boiler = alert(page.prop("alerts").unwrap(), "test_boiler");
    assert_eq!(boiler["level"], "unchecked");
    assert!(boiler["message"].as_str().unwrap().contains("test_boiler"));
}

/// A check that hangs holds the page for its time limit only.
#[laravel::test(app = with_boiler)]
async fn a_check_that_hangs_does_not_hold_the_page(app: Application) {
    let admin = administrator("owner").await;
    set_boiler(Boiler::Hanging);
    let started = Instant::now();
    let boiler = alert(&alerts(&app, &admin).await, "test_boiler");
    assert_eq!(boiler["level"], "unchecked");
    assert!(started.elapsed().as_secs() < 15, "{:?}", started.elapsed());
}

/// The dashboard loads its line after the page.
#[laravel::test(app = with_boiler)]
async fn the_dashboard_loads_its_line_after_the_page(app: Application) {
    let admin = administrator("owner").await;
    set_boiler(Boiler::Leaking);
    let page = app.get(HOME).acting_as(&admin).await.assert_ok().assert_inertia();
    page.missing("alertSummary");
    assert!(format!("{:?}", page.prop("widgets")).contains("core::AlertSummary"));
    assert_eq!(boiler_runs(), 0);
    let loaded = page.load_deferred_props().await;
    let summary = loaded.prop("alertSummary").cloned().expect("summary");
    assert!(summary["critical"].as_u64().unwrap() >= 1);
    assert!(summary["named"].as_array().unwrap().len() <= 2);
    assert_eq!(summary["url"], ALERTS);
}

/// Somebody who may only look gets no line, even when asking for it.
#[laravel::test(app = with_boiler)]
async fn the_line_of_the_dashboard_is_for_administrators(app: Application) {
    let auditor = support::staff("auditor").await;
    support::grant_role(&auditor, "view.all").await;
    set_boiler(Boiler::Leaking);
    let page = app.get(HOME).acting_as(&auditor).await.assert_ok().assert_inertia();
    page.load_deferred_props().await.equals("alertSummary", Value::Null);
    assert_eq!(boiler_runs(), 0);
}

/// What was critical stays so while the check cannot tell otherwise.
#[laravel::test(app = with_boiler)]
async fn a_critical_alert_stays_while_its_check_fails(app: Application) {
    let admin = administrator("owner").await;
    set_boiler(Boiler::Leaking);
    alerts(&app, &admin).await;
    set_boiler(Boiler::Broken);
    recheck().await.unwrap();
    let boiler = alert(&alerts(&app, &admin).await, "test_boiler");
    assert_eq!(
        (&boiler["level"], &boiler["message"]),
        (&json!("critical"), &json!("the boiler leaks"))
    );
    set_boiler(Boiler::Fine);
    recheck().await.unwrap();
    assert_eq!(alert(&alerts(&app, &admin).await, "test_boiler")["level"], "ok");
}

/// Two people looking at once share one run of a check.
#[laravel::test(app = with_boiler)]
async fn a_check_runs_once_at_a_time(_app: Application) {
    assert_test_database().await;
    set_boiler(Boiler::Slow);
    let (first, second) = laravel::task::join!(recheck(), recheck());
    for findings in [first.unwrap(), second.unwrap()] {
        let boiler = findings.iter().find(|finding| finding.name == "test_boiler").unwrap();
        assert_eq!(boiler.detail, "the boiler is fine");
    }
    assert_eq!(boiler_runs(), 1);
}

/// The scheduled refresh runs a check only when its finding ends before the next refresh.
#[laravel::test(app = with_boiler)]
async fn the_scheduled_refresh_runs_what_is_about_to_end(app: Application) {
    assert_test_database().await;
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains(TASK);
    app.freeze_time();
    refresh().await.unwrap();
    refresh().await.unwrap();
    assert_eq!(boiler_runs(), 1);
    app.travel(5.minutes());
    refresh().await.unwrap();
    assert_eq!(boiler_runs(), 2);
}

/// Before the site is installed only the checks that need no site run, as the doctor does.
#[laravel::test(app = with_boiler)]
async fn checks_of_a_site_wait_for_its_installation(_app: Application) {
    assert_test_database().await;
    db::query!("ALTER TABLE gp247_admin_config RENAME TO gp247_admin_config_away")
        .statement()
        .await
        .unwrap();
    let findings = known().await.unwrap();
    let knows = |name: &str| findings.iter().any(|finding| finding.name == name);
    assert!(knows("https") && !knows("test_boiler"));
    assert_eq!(boiler_runs(), 0);
}

/// The button is limited; pressed too often it runs nothing more and still leads back to the page.
#[laravel::test(app = with_boiler)]
async fn checking_again_is_limited(app: Application) {
    let admin = administrator("owner").await;
    app.freeze_time();
    for _ in 0..8 {
        app.post(format!("{ALERTS}/recheck"))
            .from(ALERTS)
            .acting_as(&admin)
            .await
            .assert_redirect_to(ALERTS);
    }
    assert_eq!(boiler_runs(), 6);
}
