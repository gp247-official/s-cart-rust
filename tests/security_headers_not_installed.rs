//! Feature-Test: the notice of a site that is not installed yet carries the conservative security headers, unless the
//! operator set the emergency switch.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-defaults
// @aidlc-story US-security-headers-emergency-off
// @aidlc-adr ADR-security-headers-global-policy-middleware

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;

/// The application with the notice on, as it runs on a server.
fn with_the_notice() -> Application {
    app::testing::configure()
        .with_env("GP247_INSTALL_GATE", "true")
        .create()
}

/// The same, with the emergency switch set.
fn with_the_notice_and_no_headers() -> Application {
    app::testing::configure()
        .with_env("GP247_INSTALL_GATE", "true")
        .with_env("GP247_SECURITY_HEADERS", "0")
        .create()
}

/// Drops every table of the test's own copy of the database (rolled back with the test).
async fn empty_database() {
    assert_test_database().await;
    db::query!("DROP SCHEMA public CASCADE")
        .statement()
        .await
        .expect("drop schema");
    db::query!("CREATE SCHEMA public")
        .statement()
        .await
        .expect("create schema");
}

#[laravel::test(app = with_the_notice)]
async fn the_not_installed_notice_carries_the_conservative_headers(app: Application) {
    empty_database().await;
    let notice = app.get("/").await;
    notice.assert_status(503);
    notice.assert_header("x-frame-options", "SAMEORIGIN");
    notice.assert_header("x-content-type-options", "nosniff");
    notice.assert_header("referrer-policy", "strict-origin-when-cross-origin");
    assert!(notice.header("strict-transport-security").is_none());
}

#[laravel::test(app = with_the_notice_and_no_headers)]
async fn with_the_emergency_switch_the_notice_carries_no_security_header(app: Application) {
    empty_database().await;
    let notice = app.get("/").await;
    notice.assert_status(503);
    for name in [
        "x-frame-options",
        "x-content-type-options",
        "referrer-policy",
        "permissions-policy",
    ] {
        assert!(notice.header(name).is_none(), "{name}");
    }
}
