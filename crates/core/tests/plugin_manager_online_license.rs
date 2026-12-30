//! Feature-Test: paid extensions from the marketplace. A license typed on the catalog is checked before anything
//! is downloaded; a refused one says why, is not kept and downloads nothing; what the marketplace answers about a
//! stored license replaces what this site knew; no license reaches a log.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

mod support;

use gp247_core::plugin_manager::application::lifecycle::LifecycleError;
use gp247_core::plugin_manager::application::marketplace::licenses::licenses;
use gp247_core::plugin_manager::application::online_install::{OnlineIntent, OnlineOutcome};
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::plugin_manager::domain::license::LicenseReason;
use gp247_core::testing::assert_test_database;
use laravel::db::{self, col, values};
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;
use support::extension_packages::{Package, refusal_codes};
use support::online_market::{
    GOOD_LICENSE, Offer, connected, install, install_with, main_key, market, query, running, unconnected, update,
};

/// A paid plugin at `version`.
fn paid(version: &str) -> Offer {
    Offer::of(
        Package::plugin("PayPro", version).manifest(|m| m["licensed"] = json!(true)),
        main_key(),
    )
    .paid()
}

/// Sets the status kept with the stored license.
async fn set_status(detail: &str) {
    db::table("gp247_admin_config")
        .filter(col("key").eq("Plugins.PayPro"))
        .update(values! { detail: detail })
        .await
        .expect("change the status");
}

/// A paid plugin not installed yet is installed with the license typed for it, which is then kept.
#[laravel::test(app = connected)]
async fn a_paid_plugin_is_installed_with_its_license(_app: Application) {
    assert_test_database().await;
    let http = market(vec![paid("1.0")]);
    let outcome = install_with("PayPro", Some(GOOD_LICENSE), OnlineIntent::Install)
        .await
        .expect("install");
    assert!(matches!(outcome, OnlineOutcome::Staged(_)));
    http.assert_sent(|r| {
        r.url().contains("/extension/download")
            && query(r, "license").as_deref() == Some(GOOD_LICENSE)
            && query(r, "type").as_deref() == Some("Plugins")
            && r.has_header("gp247-api-license", "site-connection-license")
    });
    let kept = licenses().await.expect("licenses");
    assert_eq!((kept[0].key.as_str(), kept[0].status.valid), ("Plugins.PayPro", true));
}

/// Without a license nothing is downloaded; with a refused one neither, the reason is named and nothing is kept.
#[laravel::test(app = connected)]
async fn a_missing_or_refused_license_downloads_nothing_and_says_why(_app: Application) {
    assert_test_database().await;
    let http = market(vec![paid("1.0")]);
    assert_eq!(refusal_codes(&install("PayPro").await), [ProblemCode::LicenseRequired]);
    for (license, reason) in [
        ("OLD-KEY", "expired"),
        ("MAJOR-KEY", "version"),
        ("WRONG", "invalid"),
        ("not a key", "invalid"),
    ] {
        let result = install_with("PayPro", Some(license), OnlineIntent::Install).await;
        let Err(LifecycleError::Refused(problems)) = result else {
            panic!("{license} was accepted");
        };
        assert_eq!(
            (problems[0].code, problems[0].detail.as_str()),
            (ProblemCode::LicenseRefused, reason)
        );
    }
    http.assert_not_sent(|r| r.url().contains("/extension/download"));
    assert!(licenses().await.expect("licenses").is_empty());
}

/// The marketplace has the last word at the download: a stored license it refuses is marked, one it accepts is
/// marked valid again; the running version goes on either way.
#[laravel::test(app = connected)]
async fn the_answer_to_a_download_updates_the_stored_license(_app: Application) {
    assert_test_database().await;
    {
        let _http = market(vec![paid("1.0")]);
        let outcome = install_with("PayPro", Some(GOOD_LICENSE), OnlineIntent::Install).await;
        let Ok(OnlineOutcome::Staged(staged)) = outcome else {
            panic!("not staged");
        };
        support::extension_packages::service()
            .await
            .approve(
                staged.group,
                "PayPro",
                &staged.permissions_hash,
                &support::online_market::operator(),
            )
            .await
            .expect("approve");
    }
    let refused = client::fake()
        .with(
            "market.example/api/v2/plugins*",
            json!({ "current_page": 1, "last_page": 1, "total": 1, "data": [paid("1.1").item] }),
        )
        .with(
            "market.example/api/v2/extension/download*",
            json!({ "error": 1, "msg": "License not available", "detail": "expired", "expire": "2026-12-01" }),
        )
        .prevent_stray_requests();
    assert_eq!(refusal_codes(&update("PayPro").await), [ProblemCode::LicenseRefused]);
    drop(refused);
    let status = licenses().await.expect("licenses").remove(0).status;
    assert_eq!((status.valid, status.reason), (false, LicenseReason::Expired));
    assert_eq!(status.expire.as_deref(), Some("2026-12-01"));
    assert_eq!(running("PayPro").await.as_deref(), Some("1.0"));

    set_status(r#"{"valid":false,"reason":"expired","expire":null,"checked":true}"#).await;
    let _http = market(vec![paid("1.1")]);
    update("PayPro").await.expect("update with the stored license");
    assert_eq!(running("PayPro").await.as_deref(), Some("1.1"));
    assert!(licenses().await.expect("licenses")[0].status.valid);
}

/// Neither the license of a download nor the connection license appears in what is logged when it fails.
#[laravel::test(app = connected)]
async fn a_failing_paid_download_logs_no_license(_app: Application) {
    assert_test_database().await;
    let logs = support::online_market::capture_logs();
    let _http = client::fake()
        .with(
            "market.example/api/v2/plugins*",
            json!({ "current_page": 1, "last_page": 1, "total": 1, "data": [paid("1.0").item] }),
        )
        .with(
            "market.example/api/v2/license/validate",
            json!({ "status": "success", "allowed": true, "reason": "none" }),
        )
        .with("market.example/api/v2/extension/download*", client::failed_connection())
        .prevent_stray_requests();
    let result = install_with("PayPro", Some(GOOD_LICENSE), OnlineIntent::Install).await;
    assert_eq!(refusal_codes(&result), [ProblemCode::MarketplaceUnreachable]);
    let text = logs.text();
    assert!(text.contains("the marketplace did not answer"), "{text}");
    assert!(
        !text.contains(GOOD_LICENSE) && !text.contains("site-connection-license"),
        "{text}"
    );
    assert!(!result.unwrap_err().to_string().contains(GOOD_LICENSE));
}

/// A site that cannot keep a secret does not take a license.
#[laravel::test(app = without_secret_key)]
async fn a_site_without_a_secret_key_takes_no_license(_app: Application) {
    assert_test_database().await;
    let http = market(vec![paid("1.0")]);
    let result = install_with("PayPro", Some(GOOD_LICENSE), OnlineIntent::Install).await;
    assert_eq!(refusal_codes(&result), [ProblemCode::SecretKeyMissing]);
    http.assert_not_sent(|r| r.url().contains("/license/validate"));
}

/// Connected test application without `GP247_SECRET_KEY`.
fn without_secret_key() -> Application {
    unconnected()
        .with_env("GP247_API_LICENSE", support::online_market::CONNECTION)
        .with_env("GP247_SECRET_KEY", "")
        .create()
}

/// While the marketplace cannot tell whether a typed license is good, the one kept before stays and nothing is
/// downloaded.
#[laravel::test(app = connected)]
async fn a_license_that_cannot_be_checked_replaces_nothing(_app: Application) {
    assert_test_database().await;
    {
        let _http = market(vec![paid("1.0")]);
        install_with("PayPro", Some(GOOD_LICENSE), OnlineIntent::Install)
            .await
            .expect("download");
    }
    let before = licenses().await.expect("licenses");
    let http = client::fake()
        .with(
            "market.example/api/v2/plugins*",
            json!({ "current_page": 1, "last_page": 1, "total": 1, "data": [paid("1.1").item] }),
        )
        .with("market.example/api/v2/license/validate", 503)
        .prevent_stray_requests();
    let result = install_with("PayPro", Some("MISTYPED"), OnlineIntent::Install).await;
    assert_eq!(refusal_codes(&result), [ProblemCode::MarketplaceUnreachable]);
    http.assert_not_sent(|r| r.url().contains("/extension/download"));
    assert_eq!(licenses().await.expect("licenses"), before);
}
