//! Feature-Test: the marketplace is a reference, never a gate. A paid plugin's license is checked when it is
//! saved and only warns when refused; update notices come from the marketplace, are kept, and never offer a
//! download; a marketplace that does not answer, or none configured, leaves everything working.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-005
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-plugin-manager-marketplace-license-and-updates

mod support;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::marketplace::{licenses, local_items, save_license, update_check};
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::license::LicenseReason;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::plugin_manager::domain::update_notice::Support;
use gp247_core::testing::assert_test_database;
use laravel::db::col;
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::extension_packages::{Package, service};

/// Marketplace API of the tests.
const MARKET: &str = "https://market.example/api/v2";

/// Test application with a marketplace configured.
fn with_marketplace() -> Application {
    support::external_services::configure()
        .with_env("GP247_LIBRARY_API", MARKET)
        .with_env("GP247_API_LICENSE", "site-connection-license")
        .create()
}

/// Installs the paid declarative plugin `Paid` 1.0.
async fn paid_plugin() {
    Package::plugin("Paid", "1.0")
        .manifest(|m| m["licensed"] = json!(true))
        .install()
        .await;
}

/// A marketplace answering `license/validate` by license value and `check-update` with `updates`.
fn marketplace(updates: Value) -> client::HttpFake {
    client::fake()
        .with(
            "market.example/api/v2/license/validate",
            |request: &Request| match request.data()["license"].as_str() {
                Some("GOOD-KEY") => {
                    json!({ "status": "success", "allowed": true, "reason": "none", "expire_at": "2027-12-31" })
                }
                Some("OLD-KEY") => {
                    json!({ "status": "success", "allowed": false, "reason": "expired", "expire_at": "2025-01-01" })
                }
                _ => json!({ "status": "success", "allowed": false, "reason": "invalid" }),
            },
        )
        .with(
            "market.example/api/v2/check-update",
            json!({ "status": "success", "data": updates }),
        )
        .prevent_stray_requests()
}

/// Saving a license asks the marketplace and stores the verdict; the key is a secret shown by its last
/// characters; the connection license goes to the marketplace host only.
#[laravel::test(app = with_marketplace)]
async fn a_saved_license_is_checked_with_the_marketplace(_app: Application) {
    assert_test_database().await;
    let http = marketplace(json!([]));
    paid_plugin().await;
    let status = save_license(ExtensionGroup::Plugins, "Paid", Some("GOOD-KEY"), &Actor::cli())
        .await
        .expect("save")
        .expect("status");
    assert!(status.valid && status.checked);
    http.assert_sent(|r| {
        r.url().ends_with("/license/validate")
            && r.has_header("gp247-api-license", "site-connection-license")
            && r.data()["key"] == "Paid"
    });
    let stored: Vec<(String, i32)> = laravel::db::table("gp247_admin_config")
        .select(["value", "security"])
        .filter(col("key").eq("Plugins.Paid"))
        .get()
        .await
        .expect("license row");
    assert_eq!(stored[0].1, 1, "a configuration secret");
    assert_ne!(stored[0].0, "GOOD-KEY");
    let shown = licenses().await.expect("licenses");
    assert_eq!(shown[0].masked, "••••-KEY");
    assert!(shown[0].status.valid);
}

/// A key the marketplace refuses is not saved: the license stored before stays, the plugin keeps running.
#[laravel::test(app = with_marketplace)]
async fn a_refused_license_is_not_saved_and_the_stored_one_stays(_app: Application) {
    assert_test_database().await;
    let _http = marketplace(json!([]));
    paid_plugin().await;
    save_license(ExtensionGroup::Plugins, "Paid", Some("GOOD-KEY"), &Actor::cli())
        .await
        .expect("save the good key");
    let refused = save_license(ExtensionGroup::Plugins, "Paid", Some("OLD-KEY"), &Actor::cli())
        .await
        .expect("asked")
        .expect("status");
    assert_eq!((refused.valid, refused.reason), (false, LicenseReason::Expired));
    let shown = licenses().await.expect("licenses");
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].masked, "••••-KEY");
    assert!(shown[0].status.valid, "the good key and its status stay");
    let snapshot = service().await.active().current().await;
    assert!(
        snapshot.is_enabled(ExtensionGroup::Plugins, "Paid", &StoreId::root()),
        "still running"
    );
    save_license(ExtensionGroup::Plugins, "Paid", None, &Actor::cli())
        .await
        .expect("clear");
    assert!(licenses().await.expect("licenses").is_empty());
}

/// The update check sends the stored license and the marketplace's verdict updates the license status: an
/// expired license only warns (on the screen and in `doctor`), the plugin keeps running.
#[laravel::test(app = with_marketplace)]
async fn the_update_check_refreshes_the_license_status_and_an_expired_one_only_warns(app: Application) {
    assert_test_database().await;
    let http = marketplace(json!([{
        "type": "Plugins", "key": "Paid", "version": "1.2", "platforms": ["rust"],
        "require_license": true, "license_reason": "expired", "license_expire_at": "2025-01-01"
    }]));
    paid_plugin().await;
    save_license(ExtensionGroup::Plugins, "Paid", Some("GOOD-KEY"), &Actor::cli())
        .await
        .expect("save");
    let snapshot = service().await.active().current().await;
    update_check(local_items(&snapshot), true).await;
    http.assert_sent(|r| {
        r.url().ends_with("/check-update")
            && r.data()["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|i| i["key"] == "Paid" && i["license"] == "GOOD-KEY"))
    });
    let shown = licenses().await.expect("licenses");
    assert_eq!(
        (shown[0].status.valid, shown[0].status.reason),
        (false, LicenseReason::Expired)
    );
    assert_eq!(shown[0].status.expire.as_deref(), Some("2025-01-01"));
    let snapshot = service().await.active().current().await;
    assert!(
        snapshot.is_enabled(ExtensionGroup::Plugins, "Paid", &StoreId::root()),
        "still running"
    );
    let doctor = app.command_args(vec!["gp247:doctor", "--json"]).await;
    assert!(doctor.output().contains("extension_licenses"), "{}", doctor.output());
    assert!(doctor.output().contains("Plugins.Paid"), "{}", doctor.output());
}

/// Newer releases for this platform are noticed (never downloaded), releases for PHP only are not, the
/// result is kept until a forced check.
#[laravel::test(app = with_marketplace)]
async fn update_notices_come_from_the_marketplace_and_are_kept(_app: Application) {
    assert_test_database().await;
    let http = marketplace(json!([
        { "type": "Plugins", "key": "Paid", "version": "1.2", "platforms": ["php", "rust"], "link": "https://gp247.net/paid" },
        { "type": "Plugins", "key": "Other", "version": "9.0", "platforms": ["rust"] }
    ]));
    paid_plugin().await;
    let snapshot = service().await.active().current().await;
    let items = local_items(&snapshot);
    let check = update_check(items.clone(), false).await;
    assert_eq!(check.notices.len(), 1);
    assert_eq!(
        (check.notices[0].key.as_str(), check.notices[0].available.as_str()),
        ("Paid", "1.2")
    );
    assert_eq!(check.notices[0].support, Support::Rust);
    http.assert_sent(|r| r.url().ends_with("/check-update") && r.data()["platform"] == "rust");

    update_check(items.clone(), false).await;
    assert_eq!(http.sent().len(), 1, "the kept result is served");
    update_check(items, true).await;
    assert_eq!(http.sent().len(), 2, "a forced check asks again");
}

/// A marketplace that does not answer leaves a `check_failed` note and a license "not checked"; with no
/// marketplace configured nothing is sent.
#[laravel::test(app = with_marketplace)]
async fn a_silent_marketplace_leaves_everything_working(_app: Application) {
    assert_test_database().await;
    let _http = client::fake().with("market.example/*", client::failed_connection());
    paid_plugin().await;
    let snapshot = service().await.active().current().await;
    let check = update_check(local_items(&snapshot), true).await;
    assert_eq!(check.error.as_deref(), Some("check_failed"));
    let status = save_license(ExtensionGroup::Plugins, "Paid", Some("GOOD-KEY"), &Actor::cli())
        .await
        .expect("saved anyway")
        .expect("status");
    assert!(!status.checked);
}

/// A site not connected to the marketplace sends nothing and says why there is no notice.
#[laravel::test(app = support::external_services::create)]
async fn a_site_not_connected_sends_nothing(_app: Application) {
    assert_test_database().await;
    let http = client::fake();
    paid_plugin().await;
    let snapshot = service().await.active().current().await;
    let check = update_check(local_items(&snapshot), true).await;
    assert!(check.notices.is_empty());
    assert_eq!(check.error.as_deref(), Some("marketplace_not_connected"));
    http.assert_nothing_sent();
}

/// The license command removes a license and refuses an empty key, on the `--json` contract.
#[laravel::test(app = with_marketplace)]
async fn the_license_command_follows_the_json_contract(app: Application) {
    assert_test_database().await;
    let _http = marketplace(json!([]));
    paid_plugin().await;
    let cleared = app
        .command_args(vec!["gp247:ext-license", "plugin", "Paid", "--clear", "--json"])
        .await;
    cleared.assert_exit_code(0);
    assert!(cleared.output().contains("\"ok\":true"), "{}", cleared.output());
    let unknown = app
        .command_args(vec!["gp247:ext-license", "plugin", "Nobody", "--clear", "--json"])
        .await;
    assert!(unknown.output().contains("not_found"), "{}", unknown.output());
}
