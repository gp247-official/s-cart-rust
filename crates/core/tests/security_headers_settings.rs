//! Feature-Test: only administrators open and save the security headers screen, and a header switched off there is gone
//! from the next response.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-settings
// @aidlc-story US-security-headers-hsts-opt-in
// @aidlc-adr ADR-security-headers-settings-hsts-kill-switch

mod support;

use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::security_headers::{LOCATOR, PAGE, SCREEN, administrator, behind_proxy, create, values};

/// Every header field of the form, switched as given, HSTS off.
fn form(frame: &'static str) -> [(&'static str, &'static str); 5] {
    [
        ("frame", frame),
        ("nosniff", "true"),
        ("referrer", "true"),
        ("permissions", "true"),
        ("hsts_max_age", "300"),
    ]
}

/// Stored value of a security header setting.
async fn stored(key: &str) -> Option<String> {
    db::query!("SELECT value FROM gp247_admin_config WHERE store_id = '0' AND key = {key}")
        .scalar::<String>()
        .await
        .expect("read setting")
}

#[laravel::test(app = create)]
async fn an_administrator_sees_the_settings_in_force_and_the_features_extensions_opened(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let admin = administrator("owner").await;
    let page = app.get(SCREEN).acting_as(&admin).await;
    let page = page.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::security/SecurityHeaders", env!("CARGO_MANIFEST_DIR"));
    page.equals("settings.frame", true)
        .equals("settings.hsts_enabled", false)
        .equals("settings.hsts_max_age", 300)
        .equals("site_is_https", false)
        .equals("emergency_off", false)
        .equals("granted.0.feature", "geolocation")
        .equals("granted.0.source", LOCATOR);
    let steps = page
        .prop("steps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(steps.len(), 7);
}

#[laravel::test(app = create)]
async fn a_header_switched_off_by_the_administrator_is_gone_from_the_next_response(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let admin = administrator("owner").await;
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .form(form("false"))
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .flash("status", "Saved")
        .equals("settings.frame", false);
    assert_eq!(stored("security_header_frame").await.as_deref(), Some("0"));
    assert_eq!(stored("security_header_nosniff").await.as_deref(), Some("1"));
    let page = app.get(PAGE).await;
    assert!(values(&page, "x-frame-options").is_empty());
    assert_eq!(values(&page, "x-content-type-options"), ["nosniff"]);
}

#[laravel::test(app = create)]
async fn a_staff_member_with_every_permission_is_still_refused(app: Application) {
    assert_test_database().await;
    let staff = support::staff("helper").await;
    support::grant_permission(&staff, "everything", "ANY::gp247_admin/*").await;
    app.get(SCREEN).acting_as(&staff).await.assert_forbidden();
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&staff)
        .form(form("false"))
        .await
        .assert_forbidden();
    assert_eq!(stored("security_header_frame").await, None);
}

#[laravel::test(app = create)]
async fn switching_hsts_on_without_an_https_site_address_is_refused_on_its_field(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let admin = administrator("owner").await;
    let mut fields = form("true").to_vec();
    fields.push(("hsts_enabled", "true"));
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .form(fields)
        .await
        .assert_redirect_back_with_errors(&["hsts_enabled"]);
    assert_eq!(stored("security_hsts_enabled").await, None);
}

#[laravel::test(app = behind_proxy)]
async fn on_an_https_site_the_administrator_switches_hsts_on(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let admin = administrator("owner").await;
    let mut fields = form("true").to_vec();
    fields.extend([("hsts_enabled", "true"), ("hsts_max_age", "86400")]);
    fields.retain(|(k, v)| !(*k == "hsts_max_age" && *v == "300"));
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .form(fields)
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .equals("site_is_https", true)
        .equals("settings.hsts_enabled", true)
        .equals("settings.hsts_max_age", 86_400);
    assert_eq!(stored("security_hsts_max_age").await.as_deref(), Some("86400"));
}

#[laravel::test(app = create)]
async fn a_save_that_leaves_a_header_out_is_refused_instead_of_switching_it_off(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let admin = administrator("owner").await;
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .form([
            ("nosniff", "true"),
            ("referrer", "true"),
            ("permissions", "true"),
            ("hsts_max_age", "300"),
        ])
        .await
        .assert_redirect_back_with_errors(&["frame"]);
    assert_eq!(stored("security_header_frame").await, None);
}
