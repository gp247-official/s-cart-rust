//! Feature-Test: every request is bound to the store that owns its host; forged forwarding headers are ignored.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-003
// @aidlc-story US-CMP-forwarded-host-ignored
// @aidlc-story US-CMP-store-id-string-binding
// @aidlc-adr ADR-compat-foundation-store-resolution-by-host

mod support;

use laravel::testing::prelude::*;
use support::{STORE_PROBE, insert_store};

const VENDOR_ID: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";
const VENDOR_DOMAIN: &str = "vendor.example.com";

/// Test application that trusts one reverse proxy at 10.0.0.1.
fn behind_proxy() -> Application {
    support::configure()
        .with_env("GP247_TRUSTED_PROXIES", "10.0.0.1")
        .create()
}

/// Test application whose operator listed a catch-all range as the trusted proxy.
fn trusting_everyone() -> Application {
    support::configure()
        .with_env("GP247_TRUSTED_PROXIES", "10.0.0.1, 0.0.0.0/0")
        .create()
}

/// Test application whose trusted-proxy setting is not an address.
fn misconfigured_proxy() -> Application {
    support::configure()
        .with_env("GP247_TRUSTED_PROXIES", "not-an-address")
        .create()
}

/// A shopper on a store's own domain sees that store.
#[laravel::test(app = support::create)]
async fn a_request_on_a_store_domain_is_served_by_that_store(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(VENDOR_ID, "vendor", VENDOR_DOMAIN).await;
    app.get(format!("http://{VENDOR_DOMAIN}{STORE_PROBE}"))
        .await
        .assert_ok()
        .assert_see(VENDOR_ID);
}

/// The site's own address (APP_URL) is served by the root store.
#[laravel::test(app = support::create)]
async fn the_site_address_is_served_by_the_root_store(app: Application) {
    gp247_core::testing::assert_test_database().await;
    assert_eq!(app.get(STORE_PROBE).await.assert_ok().text(), "1");
}

/// A host that belongs to no store is refused instead of showing another store's pages.
#[laravel::test(app = support::create)]
async fn a_host_that_belongs_to_no_store_is_refused(app: Application) {
    gp247_core::testing::assert_test_database().await;
    app.get(format!("http://unknown.example.net{STORE_PROBE}"))
        .await
        .assert_status(400);
}

/// A closed store's domain is refused like an unknown host.
#[laravel::test(app = support::create)]
async fn a_closed_store_domain_is_refused(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(VENDOR_ID, "vendor", VENDOR_DOMAIN).await;
    laravel::db::query!("UPDATE gp247_admin_store SET status = 0 WHERE id = {VENDOR_ID}")
        .update()
        .await
        .expect("close store");
    app.get(format!("http://{VENDOR_DOMAIN}{STORE_PROBE}"))
        .await
        .assert_status(400);
}

/// A visitor cannot switch store by sending X-Forwarded-Host when no proxy is trusted.
#[laravel::test(app = support::create)]
async fn a_forged_forwarded_host_from_a_visitor_is_ignored(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(VENDOR_ID, "vendor", VENDOR_DOMAIN).await;
    assert_eq!(
        app.get(STORE_PROBE)
            .header("x-forwarded-host", VENDOR_DOMAIN)
            .await
            .assert_ok()
            .text(),
        "1"
    );
    assert_eq!(
        app.get(STORE_PROBE)
            .header("x-forwarded-host", "evil.test")
            .await
            .assert_ok()
            .text(),
        "1"
    );
}

/// X-Forwarded-Host from an address that is not the configured proxy is ignored too.
#[laravel::test(app = behind_proxy)]
async fn a_forwarded_host_from_an_untrusted_address_is_ignored(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(VENDOR_ID, "vendor", VENDOR_DOMAIN).await;
    assert_eq!(
        app.get(STORE_PROBE)
            .with_ip([203, 0, 113, 9])
            .header("x-forwarded-host", VENDOR_DOMAIN)
            .await
            .assert_ok()
            .text(),
        "1"
    );
}

/// Behind the configured reverse proxy, the original host it forwards picks the store.
#[laravel::test(app = behind_proxy)]
async fn the_trusted_proxy_forwards_the_original_host(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(VENDOR_ID, "vendor", VENDOR_DOMAIN).await;
    app.get(STORE_PROBE)
        .with_ip([10, 0, 0, 1])
        .header("x-forwarded-host", VENDOR_DOMAIN)
        .await
        .assert_ok()
        .assert_see(VENDOR_ID);
}

/// Listing every address as a trusted proxy is refused, so no visitor can pick the store with X-Forwarded-Host.
#[laravel::test(app = trusting_everyone)]
async fn a_catch_all_trusted_proxy_setting_trusts_no_proxy(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(VENDOR_ID, "vendor", VENDOR_DOMAIN).await;
    assert_eq!(
        app.get(STORE_PROBE)
            .with_ip([10, 0, 0, 1])
            .header("x-forwarded-host", VENDOR_DOMAIN)
            .await
            .assert_ok()
            .text(),
        "1"
    );
}

/// A trusted-proxy setting that is not an address trusts no proxy instead of stopping the site.
#[laravel::test(app = misconfigured_proxy)]
async fn an_invalid_trusted_proxy_setting_trusts_no_proxy(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(VENDOR_ID, "vendor", VENDOR_DOMAIN).await;
    assert_eq!(
        app.get(STORE_PROBE)
            .with_ip([10, 0, 0, 1])
            .header("x-forwarded-host", VENDOR_DOMAIN)
            .await
            .assert_ok()
            .text(),
        "1"
    );
}

/// A domain two open stores both saved is refused until the operator keeps it on one store.
#[laravel::test(app = support::create)]
async fn a_domain_saved_by_two_stores_is_refused(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(VENDOR_ID, "vendor", VENDOR_DOMAIN).await;
    insert_store("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0W", "copy", "Vendor.Example.com").await;
    app.get(format!("http://{VENDOR_DOMAIN}{STORE_PROBE}"))
        .await
        .assert_status(400);
}

/// The site address stays with the root store even when another store saved it as its domain.
#[laravel::test(app = support::create)]
async fn the_site_address_stays_with_the_root_store_even_if_another_store_saved_it(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(VENDOR_ID, "vendor", "localhost").await;
    assert_eq!(app.get(STORE_PROBE).await.assert_ok().text(), "1");
}

/// An address longer than any real one is refused before anything is stored for the visitor who sent it.
#[laravel::test(app = support::create)]
async fn an_endless_address_is_refused(app: Application) {
    let address = |length: usize| format!("{STORE_PROBE}?q={}", "x".repeat(length));
    app.get(address(3000)).await.assert_ok();
    let refused = app.get(address(5000)).await;
    refused.assert_status(414);
    assert!(refused.header("set-cookie").is_none(), "no session was made");
}
