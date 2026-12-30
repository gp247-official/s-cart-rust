//! Feature-Test: every response of a new site carries the conservative security headers that suit it, and a header
//! something else already set is never replaced or sent twice.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-defaults
// @aidlc-story US-security-headers-respect-server
// @aidlc-adr ADR-security-headers-global-policy-middleware

mod support;

use gp247_core::testing::assert_test_database;
use laravel::testing::prelude::*;
use support::security_headers::{
    API, DOWNLOAD, FRAMED, JSON, PAGE, REDIRECT, SCREEN, administrator, create, headers, store, values,
};

const FRAME: &str = "x-frame-options";
const NOSNIFF: &str = "x-content-type-options";
const REFERRER: &str = "referrer-policy";
const PERMISSIONS: &str = "permissions-policy";
const HSTS: &str = "strict-transport-security";

#[laravel::test(app = create)]
async fn a_page_of_a_new_site_carries_the_four_default_headers(app: Application) {
    assert_test_database().await;
    let page = app.get(PAGE).await;
    page.assert_ok();
    assert_eq!(values(&page, FRAME), ["SAMEORIGIN"]);
    assert_eq!(values(&page, NOSNIFF), ["nosniff"]);
    assert_eq!(values(&page, REFERRER), ["strict-origin-when-cross-origin"]);
    assert_eq!(
        values(&page, PERMISSIONS),
        ["camera=(), microphone=(), geolocation=(self)"],
        "the store locator extension keeps location usable"
    );
    assert!(values(&page, HSTS).is_empty());
}

#[laravel::test(app = create)]
async fn the_admin_screens_carry_the_default_headers_too(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner").await;
    let login = app.get("/gp247_admin/auth/login").await;
    assert_eq!(values(&login, FRAME), ["SAMEORIGIN"]);
    let screen = app.get(SCREEN).acting_as(&admin).await;
    screen.assert_ok();
    assert_eq!(values(&screen, FRAME), ["SAMEORIGIN"]);
    assert_eq!(values(&screen, PERMISSIONS).len(), 1);
}

#[laravel::test(app = create)]
async fn a_json_answer_only_gets_nosniff_and_referrer_policy(app: Application) {
    assert_test_database().await;
    for path in [JSON, API] {
        let answer = app.get(path).await;
        answer.assert_ok();
        assert_eq!(values(&answer, NOSNIFF), ["nosniff"], "{path}");
        assert_eq!(values(&answer, REFERRER).len(), 1, "{path}");
        assert!(values(&answer, FRAME).is_empty(), "{path}");
        assert!(values(&answer, PERMISSIONS).is_empty(), "{path}");
    }
}

#[laravel::test(app = create)]
async fn a_download_only_gets_nosniff(app: Application) {
    assert_test_database().await;
    let file = app.get(DOWNLOAD).await;
    file.assert_ok();
    assert_eq!(values(&file, NOSNIFF), ["nosniff"]);
    for absent in [FRAME, REFERRER, PERMISSIONS] {
        assert!(values(&file, absent).is_empty(), "{absent}");
    }
}

#[laravel::test(app = create)]
async fn a_page_that_does_not_exist_still_carries_the_headers(app: Application) {
    assert_test_database().await;
    let missing = app.get("/__sh/nothing-here").await;
    missing.assert_not_found();
    assert_eq!(values(&missing, NOSNIFF), ["nosniff"]);
}

#[laravel::test(app = create)]
async fn a_redirect_keeps_the_address_private_when_leaving_the_site(app: Application) {
    assert_test_database().await;
    let redirect = app.get(REDIRECT).await;
    assert_eq!(values(&redirect, REFERRER), ["strict-origin-when-cross-origin"]);
}

#[laravel::test(app = create)]
async fn a_header_a_page_set_itself_is_kept_and_never_sent_twice(app: Application) {
    assert_test_database().await;
    let framed = app.get(FRAMED).await;
    framed.assert_ok();
    assert_eq!(values(&framed, FRAME), ["DENY"]);
    assert_eq!(values(&framed, NOSNIFF), ["nosniff"]);
}

#[laravel::test(app = create)]
async fn a_header_switched_off_on_the_screen_is_not_sent_by_anything_in_the_application(app: Application) {
    assert_test_database().await;
    store(headers(false, false, true, true)).await;
    let page = app.get(PAGE).await;
    page.assert_ok();
    assert!(
        values(&page, FRAME).is_empty() && values(&page, NOSNIFF).is_empty(),
        "the framework's own security headers must not come back"
    );
    assert_eq!(values(&page, REFERRER).len(), 1);
}

#[laravel::test(app = create)]
async fn when_the_settings_cannot_be_read_the_conservative_headers_are_still_sent(app: Application) {
    assert_test_database().await;
    // WHY saved first: the settings say "every header off", so the headers below can only come from the fallback.
    store(headers(false, false, false, false)).await;
    laravel::db::query!("ALTER TABLE gp247_admin_config RENAME TO gp247_admin_config_away")
        .statement()
        .await
        .expect("hide the settings table");
    let page = app.get(PAGE).await;
    assert_eq!(values(&page, FRAME), ["SAMEORIGIN"]);
    assert_eq!(values(&page, NOSNIFF), ["nosniff"]);
    assert_eq!(values(&page, REFERRER).len(), 1);
    assert_eq!(values(&page, PERMISSIONS).len(), 1);
}
