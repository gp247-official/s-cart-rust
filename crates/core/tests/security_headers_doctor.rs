//! Feature-Test: `gp247:doctor` reports the security header settings without calling anything, and with
//! `--probe-headers` compares the headers visitors really receive with the settings.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-doctor-checks
// @aidlc-story US-security-headers-respect-server
// @aidlc-story US-security-headers-emergency-off
// @aidlc-story US-security-headers-no-source-maps
// @aidlc-adr ADR-security-headers-doctor-checks-and-probe

mod support;

use gp247_core::security_headers::application::settings::{HSTS_ENABLED, HSTS_MAX_AGE};
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::security_headers::{configure, emergency_off, headers, store};

/// Address the probe asks in these tests.
const SITE: &str = "http://shop.test";

/// Application whose site address is [`SITE`].
fn on_site() -> Application {
    configure().with_env("APP_URL", SITE).create()
}

/// The JSON envelope of a `--json` run.
fn envelope(output: &str) -> Value {
    let line = output
        .lines()
        .find(|l| l.trim_start().starts_with('{'))
        .expect("JSON envelope");
    serde_json::from_str(line).expect("JSON")
}

/// The doctor line named `name`, if printed.
fn line<'a>(envelope: &'a Value, name: &str) -> Option<&'a Value> {
    envelope["data"]["checks"]
        .as_array()
        .and_then(|checks| checks.iter().find(|row| row["name"] == name))
}

/// Runs the doctor with `args` on an installed site and returns its envelope.
async fn doctor(app: &Application, args: &[&str]) -> Value {
    support::insert_store("1", "root", "localhost").await;
    let mut all = vec!["gp247:doctor", "--json"];
    all.extend_from_slice(args);
    let result = app.command_args(all).await;
    envelope(result.output())
}

/// Saves a raw HSTS value, as an older site or a hand edit could have left it.
async fn force_hsts_on() {
    for (key, value) in [(HSTS_ENABLED, "1"), (HSTS_MAX_AGE, "300")] {
        db::query!(
            r#"INSERT INTO gp247_admin_config ("group", code, key, value, store_id) VALUES ('global', 'security_headers', {key}, {value}, '0')"#
        )
        .update()
        .await
        .expect("write setting");
    }
}

#[laravel::test(app = on_site)]
async fn a_new_site_passes_and_the_doctor_asks_nothing_without_the_option(app: Application) {
    assert_test_database().await;
    let http = client::fake();
    let report = doctor(&app, &[]).await;
    let settings = line(&report, "security_headers").expect("security_headers line");
    assert_eq!(settings["status"], "pass", "{settings}");
    assert!(line(&report, "security_headers_live").is_none());
    assert_eq!(
        line(&report, "source_maps").expect("source_maps line")["status"],
        "pass"
    );
    http.assert_nothing_sent();
}

#[laravel::test(app = on_site)]
async fn headers_switched_off_are_listed_for_information(app: Application) {
    assert_test_database().await;
    store(headers(false, true, true, false)).await;
    let report = doctor(&app, &[]).await;
    let settings = line(&report, "security_headers").expect("security_headers line");
    assert_eq!(settings["status"], "pass");
    assert_eq!(
        settings["items"],
        serde_json::json!(["X-Frame-Options", "Permissions-Policy"])
    );
}

#[laravel::test(app = on_site)]
async fn hsts_on_a_site_address_without_https_is_reported(app: Application) {
    assert_test_database().await;
    force_hsts_on().await;
    let report = doctor(&app, &[]).await;
    let settings = line(&report, "security_headers").expect("security_headers line");
    assert_eq!(settings["status"], "warn");
    // WHY the detail: only the critical level says to switch HSTS off; the doctor prints warning and critical alike.
    assert!(
        settings["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("switch HSTS off or fix APP_URL"),
        "{settings}"
    );
}

#[laravel::test(app = emergency_off)]
async fn the_emergency_switch_is_reported(app: Application) {
    assert_test_database().await;
    let report = doctor(&app, &[]).await;
    let settings = line(&report, "security_headers").expect("security_headers line");
    assert_eq!(settings["status"], "warn");
    assert!(
        settings["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("GP247_SECURITY_HEADERS=0")
    );
}

#[laravel::test(app = on_site)]
async fn the_probe_passes_when_visitors_receive_the_headers_as_configured(app: Application) {
    assert_test_database().await;
    let http = client::fake().with(
        "shop.test*",
        client::response()
            .header("x-frame-options", "SAMEORIGIN")
            .header("x-content-type-options", "nosniff")
            .header("referrer-policy", "strict-origin-when-cross-origin")
            .header("permissions-policy", "camera=(), microphone=(), geolocation=(self)"),
    );
    let report = doctor(&app, &["--probe-headers"]).await;
    let live = line(&report, "security_headers_live").expect("live line");
    assert_eq!(live["status"], "pass", "{live}");
    http.assert_sent(|request| request.url().starts_with(SITE));
}

#[laravel::test(app = on_site)]
async fn the_probe_warns_about_missing_and_replaced_headers_and_one_switched_off_that_still_arrives(app: Application) {
    assert_test_database().await;
    store(headers(true, true, true, false)).await;
    let _http = client::fake().with(
        "shop.test*",
        client::response()
            .header("x-frame-options", "DENY")
            .header("x-content-type-options", "nosniff")
            .header("permissions-policy", "camera=()"),
    );
    let report = doctor(&app, &["--probe-headers"]).await;
    let live = line(&report, "security_headers_live").expect("live line");
    assert_eq!(live["status"], "warn", "{live}");
    assert_eq!(
        live["items"],
        serde_json::json!([
            "X-Frame-Options is \"DENY\" instead of the configured value",
            "Referrer-Policy is missing",
            "Permissions-Policy is switched off but still sent",
        ])
    );
}

#[laravel::test(app = on_site)]
async fn a_probe_that_gets_no_answer_says_it_could_not_check_without_failing(app: Application) {
    assert_test_database().await;
    let _http = client::fake().with("shop.test*", client::failed_connection());
    support::insert_store("1", "root", "localhost").await;
    let result = app.command_args(["gp247:doctor", "--json", "--probe-headers"]).await;
    let report = envelope(result.output());
    let live = line(&report, "security_headers_live").expect("live line");
    assert_eq!(live["status"], "pass");
    assert!(
        live["detail"]
            .as_str()
            .unwrap_or_default()
            .starts_with("could not check"),
        "{live}"
    );
}
