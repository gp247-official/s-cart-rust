//! Feature-Test: connecting the site to the marketplace. Nothing is sent before an administrator connects it; the
//! license the marketplace gives is kept encrypted, never shown, and `GP247_API_LICENSE` wins over it.
// @aidlc-unit plugin-manager
// @aidlc-story US-CLI-register-license
// @aidlc-story US-PLG-002
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

mod support;

use gp247_core::plugin_manager::application::marketplace::connection::{
    Readiness, connect, connection_view, disconnect, readiness,
};
use gp247_core::plugin_manager::application::marketplace::updates::{local_items, update_check};
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::testing::assert_test_database;
use laravel::db::{self, col};
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;
use support::extension_packages::{Package, refusal_codes, service};
use support::online_market::{Offer, install, main_key, market, operator, unconnected};

/// License the fake marketplace gives.
const GIVEN: &str = "GPLA.a1B2c3D4.20261225080000";

/// Test application not connected yet.
fn fresh() -> Application {
    unconnected().create()
}

/// Test application whose marketplace is turned off.
fn turned_off() -> Application {
    unconnected().with_env("GP247_LIBRARY_API", "off").create()
}

/// Test application of a binary without marketplace keys.
fn without_keys() -> Application {
    unconnected()
        .with_env("GP247_TEST_MARKETPLACE_KEYS", "none")
        .with_env("GP247_API_LICENSE", support::online_market::CONNECTION)
        .create()
}

/// Test application that trusts what a release trusts: only the compiled-in marketplace keys.
fn with_the_released_keys() -> Application {
    unconnected()
        .with_env("GP247_TEST_MARKETPLACE_KEYS", "")
        .with_env("GP247_TEST_RETIRED_MARKETPLACE_KEYS", "")
        .with_env("GP247_API_LICENSE", support::online_market::CONNECTION)
        .create()
}

/// Test application on an address of this machine, with the settings a new site has.
fn new_local_site() -> Application {
    support::external_services::configure()
        .with_env("APP_URL", "http://localhost:8000")
        .create()
}

/// Before the site is connected neither an install, nor a check for updates, asked for or by the hourly task, sends
/// anything.
#[laravel::test(app = fresh)]
async fn nothing_is_sent_before_the_site_is_connected(_app: Application) {
    assert_test_database().await;
    let http = market(vec![Offer::of(Package::plugin("Banner", "1.0"), main_key())]);
    assert_eq!(readiness().await.expect("state"), Readiness::NotConnected);
    assert_eq!(
        refusal_codes(&install("Banner").await),
        [ProblemCode::MarketplaceNotConnected]
    );
    let snapshot = service().await.active().current().await;
    let items = local_items(&snapshot);
    for asked_by_an_administrator in [true, false] {
        let check = update_check(items.clone(), asked_by_an_administrator).await;
        assert_eq!(check.error.as_deref(), Some("marketplace_not_connected"));
    }
    http.assert_nothing_sent();
}

/// Connecting registers the site's address, keeps the license encrypted, and the next request carries it.
#[laravel::test(app = fresh)]
async fn connecting_keeps_the_license_encrypted_and_uses_it(_app: Application) {
    assert_test_database().await;
    let http = market(vec![Offer::of(Package::plugin("Banner", "1.0"), main_key())]);
    connect(&operator()).await.expect("connect");
    http.assert_sent(|r| {
        r.url().ends_with("/register-license")
            && r.has_header("gp247-api-domain", "https://shop.example.com")
            && r.header("gp247-api-license").is_none()
    });
    let rows: Vec<(String, i32)> = db::table("gp247_admin_config")
        .select(["value", "security"])
        .filter(col("key").eq("marketplace_connection"))
        .get()
        .await
        .expect("row");
    assert_eq!(rows[0].1, 1, "a configuration secret");
    assert!(!rows[0].0.contains("GPLA"));
    let view = connection_view().await.expect("view");
    assert_eq!((view.readiness, view.local_site), (Readiness::Ready, false));
    assert!(!serde_json::to_string(&view).expect("json").contains("GPLA"));
    install("Banner").await.expect("install");
    http.assert_sent(|r| r.url().contains("/plugins") && r.has_header("gp247-api-license", GIVEN));

    disconnect(&operator()).await.expect("disconnect");
    assert_eq!(readiness().await.expect("state"), Readiness::NotConnected);
}

/// A license set in the environment is the one sent.
#[laravel::test(app = support::online_market::connected)]
async fn a_license_in_the_environment_wins(_app: Application) {
    assert_test_database().await;
    let http = market(vec![Offer::of(Package::plugin("Banner", "1.0"), main_key())]);
    assert!(connection_view().await.expect("view").from_environment);
    connect(&operator()).await.expect("connect");
    install("Banner").await.expect("install");
    http.assert_sent(|r| {
        r.url().contains("/plugins") && r.has_header("gp247-api-license", support::online_market::CONNECTION)
    });
}

/// A marketplace that is down, refuses or answers nonsense leaves the site unconnected and says which it was.
#[laravel::test(app = fresh)]
async fn a_failed_registration_connects_nothing(_app: Application) {
    assert_test_database().await;
    let cases = [
        (client::response().status(500), ProblemCode::MarketplaceUnreachable),
        (client::response().status(403), ProblemCode::MarketplaceRefused),
        (
            client::response().json(json!({ "status": "error" })),
            ProblemCode::MarketplaceBadResponse,
        ),
        (
            client::response().json(json!({ "status": "success", "data": { "license": "bad\nheader" } })),
            ProblemCode::MarketplaceBadResponse,
        ),
    ];
    for (answer, expected) in cases {
        let _http = client::fake().with("market.example/*", answer).prevent_stray_requests();
        assert_eq!(refusal_codes(&connect(&operator()).await), [expected]);
        assert_eq!(readiness().await.expect("state"), Readiness::NotConnected);
    }
}

/// `off` instead of an address turns everything off.
#[laravel::test(app = turned_off)]
async fn the_marketplace_can_be_turned_off(_app: Application) {
    assert_test_database().await;
    let http = market(Vec::new());
    assert_eq!(readiness().await.expect("state"), Readiness::Off);
    assert_eq!(refusal_codes(&install("Banner").await), [ProblemCode::MarketplaceOff]);
    assert_eq!(
        refusal_codes(&connect(&operator()).await),
        [ProblemCode::MarketplaceOff]
    );
    http.assert_nothing_sent();
}

/// A released S-Cart can install online once connected, and only takes what the marketplace's own keys signed.
#[laravel::test(app = with_the_released_keys)]
async fn a_release_takes_only_what_the_marketplace_signed(_app: Application) {
    assert_test_database().await;
    let _http = market(vec![Offer::of(Package::plugin("Banner", "1.0"), main_key())]);
    assert_eq!(readiness().await.expect("state"), Readiness::Ready);
    assert_eq!(
        refusal_codes(&install("Banner").await),
        [ProblemCode::SignatureUntrusted]
    );
}

/// A binary without marketplace keys installs nothing online and says so; the catalog can still be read.
#[laravel::test(app = without_keys)]
async fn without_marketplace_keys_nothing_is_installed_online(_app: Application) {
    assert_test_database().await;
    let http = market(vec![Offer::of(Package::plugin("Banner", "1.0"), main_key())]);
    assert_eq!(readiness().await.expect("state"), Readiness::NoKeys);
    assert_eq!(
        refusal_codes(&install("Banner").await),
        [ProblemCode::MarketplaceNoKeys]
    );
    http.assert_nothing_sent();
}

/// A new site points at the GP247 marketplace, is not connected, and is told when its address is this machine.
#[laravel::test(app = new_local_site)]
async fn a_new_site_is_not_connected_and_is_warned_about_a_local_address(_app: Application) {
    assert_test_database().await;
    let view = connection_view().await.expect("view");
    assert_eq!((view.readiness, view.local_site), (Readiness::NotConnected, true));
    assert_eq!(view.site, "http://localhost:8000");
}
