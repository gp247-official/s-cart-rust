//! Feature-Test: updating from the marketplace. The new version takes over only when every check has passed; a
//! failure at any step leaves the running version, and the update can be tried again.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-online-install
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer

mod support;

use gp247_core::plugin_manager::application::lifecycle::StagedStatus;
use gp247_core::plugin_manager::application::marketplace::connection::connect;
use gp247_core::plugin_manager::application::marketplace::updates::{cached_update_check, local_items, update_check};
use gp247_core::plugin_manager::application::online_install::OnlineOutcome;
use gp247_core::plugin_manager::application::records::{Actor, find_record};
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use laravel::testing::prelude::*;
use serde_json::json;
use support::extension_packages::{Package, refusal_codes, service};
use support::online_market::{
    Offer, connected, install, install_and_approve, main_key, market, running, stranger_key, update,
};

/// Version `version` of the plugin the tests update.
fn banner(version: &str) -> Offer {
    Offer::of(Package::plugin("Banner", version), main_key())
}

/// Installs version 1.0 from the marketplace.
async fn running_one() {
    let _http = market(vec![banner("1.0")]);
    install_and_approve("Banner").await;
}

/// The version waiting for approval, if any.
async fn pending() -> Option<String> {
    find_record(ExtensionGroup::Plugins, "Banner")
        .await
        .expect("record")
        .and_then(|record| record.pending_version)
}

/// An update asking for the same permissions runs at once, and the former version can be served again.
#[laravel::test(app = connected)]
async fn an_update_with_the_same_permissions_runs_at_once(_app: Application) {
    assert_test_database().await;
    running_one().await;
    let _http = market(vec![banner("1.1")]);
    let outcome = update("Banner").await.expect("update");
    assert!(matches!(outcome, OnlineOutcome::Staged(staged) if staged.status == StagedStatus::Activated));
    assert_eq!(running("Banner").await.as_deref(), Some("1.1"));
    let back = service()
        .await
        .rollback(ExtensionGroup::Plugins, "Banner", &Actor::cli())
        .await
        .expect("roll back");
    assert_eq!(back.as_str(), "1.0");
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
    update("Banner")
        .await
        .expect("the version left behind can be installed again");
    assert_eq!(running("Banner").await.as_deref(), Some("1.1"));
}

/// An update asking for more waits for approval while the running version goes on.
#[laravel::test(app = connected)]
async fn an_update_asking_for_more_waits_while_the_old_version_runs(_app: Application) {
    assert_test_database().await;
    running_one().await;
    let more = Package::plugin("Banner", "1.1")
        .file("public/app.js", "console.log(1)")
        .manifest(|m| {
            m["permissions"] = json!(["admin.menu", "admin.config", "storefront.blocks", "storefront.scripts"]);
        });
    let _http = market(vec![Offer::of(more, main_key())]);
    let outcome = update("Banner").await.expect("update");
    assert!(matches!(outcome, OnlineOutcome::Staged(staged) if staged.status == StagedStatus::PendingApproval));
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
    assert_eq!(pending().await.as_deref(), Some("1.1"));
}

/// The marketplace cannot bring an older version back, and says when there is nothing newer.
#[laravel::test(app = connected)]
async fn an_older_version_never_replaces_a_newer_one(_app: Application) {
    assert_test_database().await;
    {
        let _http = market(vec![banner("1.2")]);
        install_and_approve("Banner").await;
    }
    let http = market(vec![banner("1.1")]);
    assert_eq!(refusal_codes(&install("Banner").await), [ProblemCode::DowngradeRefused]);
    assert_eq!(
        update("Banner").await.expect("asked"),
        OnlineOutcome::UpToDate { version: "1.2".into() }
    );
    http.assert_not_sent(|r| r.url().contains("/process/filev3"));
    drop(http);
    // A listing that lies about the version does not help: the package's own manifest decides.
    let _http = market(vec![banner("1.1").with(|item| item["version"] = json!("1.3"))]);
    assert_eq!(refusal_codes(&update("Banner").await), [ProblemCode::DowngradeRefused]);
    assert_eq!(running("Banner").await.as_deref(), Some("1.2"));
}

/// The version the marketplace offers is the one running: installing says so, updating is a normal outcome.
#[laravel::test(app = connected)]
async fn the_version_running_is_not_installed_twice(_app: Application) {
    assert_test_database().await;
    running_one().await;
    let _http = market(vec![banner("1.0")]);
    assert_eq!(refusal_codes(&install("Banner").await), [ProblemCode::AlreadyInstalled]);
    assert_eq!(
        update("Banner").await.expect("asked"),
        OnlineOutcome::UpToDate { version: "1.0".into() }
    );
}

/// A version that cannot update the running one directly is refused.
#[laravel::test(app = connected)]
async fn a_version_below_the_update_floor_is_refused(_app: Application) {
    assert_test_database().await;
    running_one().await;
    let jump = Package::plugin("Banner", "3.0").manifest(|m| m["minUpdateFrom"] = json!("2.0"));
    let _http = market(vec![Offer::of(jump, main_key())]);
    assert_eq!(refusal_codes(&update("Banner").await), [ProblemCode::UpdateFromTooOld]);
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
}

/// What is not installed cannot be updated; nothing is asked of the marketplace.
#[laravel::test(app = connected)]
async fn what_is_not_installed_is_not_updated(_app: Application) {
    assert_test_database().await;
    let http = market(vec![banner("1.0")]);
    assert_eq!(refusal_codes(&update("Banner").await), [ProblemCode::NotInstalled]);
    http.assert_nothing_sent();
}

/// Whatever fails in the download or the package, the running version goes on, nothing is left waiting, and the
/// update succeeds once the marketplace serves it right.
#[laravel::test(app = connected)]
async fn a_failed_download_or_package_leaves_the_running_version(_app: Application) {
    assert_test_database().await;
    running_one().await;
    let good = banner("1.1");
    let failures = [
        good.clone().serving(b"broken".to_vec(), false),
        good.clone().serving(b"broken".to_vec(), true),
        Offer::of(Package::plugin("Banner", "1.1"), stranger_key())
            .with(|item| item["signer_key_id"] = json!(main_key().key_id)),
        Offer::of(
            Package::plugin("Banner", "1.1").file("views/blocks/banner_banner.html", "{% if %}"),
            main_key(),
        ),
        Offer::of(Package::plugin("Banner", "1.1").file("run.php", "<?php"), main_key()),
    ];
    for offer in failures {
        let _http = market(vec![offer]);
        update("Banner").await.expect_err("refused");
        assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
        assert_eq!(pending().await, None);
    }
    let _http = market(vec![good]);
    update("Banner").await.expect("update");
    assert_eq!(running("Banner").await.as_deref(), Some("1.1"));
}

/// A database failure while the new version takes over leaves the running version and nothing waiting; the same
/// update then succeeds.
#[laravel::test(app = connected)]
async fn a_failure_while_taking_over_leaves_nothing_behind(_app: Application) {
    assert_test_database().await;
    running_one().await;
    let _http = market(vec![banner("1.1")]);
    // The trigger refuses only the write of the new installed version, the last step of taking over.
    laravel::db::query!(
        "CREATE FUNCTION gp247_test_refuse() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN IF NEW.key = 'Banner_installed_version' AND NEW.value = '1.1' THEN RAISE EXCEPTION 'refused'; END IF; \
         RETURN NEW; END $$",
    )
    .statement()
    .await
    .expect("create function");
    laravel::db::query!(
        "CREATE TRIGGER gp247_test_refuse BEFORE INSERT OR UPDATE ON gp247_admin_config \
         FOR EACH ROW EXECUTE FUNCTION gp247_test_refuse()",
    )
    .statement()
    .await
    .expect("create trigger");
    update("Banner").await.expect_err("the database refused");
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
    assert_eq!(pending().await, None, "nothing waits");
    laravel::db::query!("DROP TRIGGER gp247_test_refuse ON gp247_admin_config")
        .statement()
        .await
        .expect("drop trigger");
    update("Banner").await.expect("the update can be tried again");
    assert_eq!(running("Banner").await.as_deref(), Some("1.1"));
}

/// A database failure while the new version is recorded leaves no files that would refuse the next try.
#[laravel::test(app = connected)]
async fn a_failure_while_recording_leaves_no_files_behind(_app: Application) {
    assert_test_database().await;
    running_one().await;
    let _http = market(vec![banner("1.1")]);
    laravel::db::query!(
        "ALTER TABLE gp247_admin_extension ADD CONSTRAINT gp247_test_refuse CHECK (pending_version IS NULL)"
    )
    .statement()
    .await
    .expect("add constraint");
    update("Banner").await.expect_err("the database refused");
    let folder = service().await.config().plugin_dir().join("Banner").join("1.1");
    assert!(!folder.exists(), "files nobody recorded");
    laravel::db::query!("ALTER TABLE gp247_admin_extension DROP CONSTRAINT gp247_test_refuse")
        .statement()
        .await
        .expect("drop constraint");
    update("Banner").await.expect("the update can be tried again");
    assert_eq!(running("Banner").await.as_deref(), Some("1.1"));
}

/// What the marketplace does not list has no update there; that is not a failure.
#[laravel::test(app = connected)]
async fn an_extension_the_marketplace_does_not_list_is_up_to_date(_app: Application) {
    assert_test_database().await;
    running_one().await;
    let _http = market(vec![Offer::of(Package::plugin("BannerPro", "2.0"), main_key())]);
    assert_eq!(
        update("Banner").await.expect("asked"),
        OnlineOutcome::UpToDate { version: "1.0".into() }
    );
}

/// A failed check keeps the notices known before; connecting again forgets them.
#[laravel::test(app = connected)]
async fn a_failed_check_keeps_the_notices_known_before(_app: Application) {
    assert_test_database().await;
    running_one().await;
    let snapshot = service().await.active().current().await;
    let items = || local_items(&snapshot);
    {
        let _http = market(Vec::new()).with(
            "market.example/api/v2/check-update",
            json!({ "status": "success", "data": [
                { "type": "Plugins", "key": "Banner", "version": "1.1", "platforms": ["rust"] }
            ]}),
        );
        assert_eq!(update_check(items(), true).await.notices.len(), 1);
    }
    let _http = laravel::http::client::fake()
        .with("market.example/api/v2/check-update", 503)
        .with(
            "market.example/api/v2/register-license",
            json!({ "status": "success", "data": { "license": "GPLA.new" } }),
        );
    let failed = update_check(items(), true).await;
    assert_eq!(
        (failed.notices.len(), failed.error.as_deref()),
        (1, Some("check_failed"))
    );
    connect(&Actor::cli()).await.expect("connect again");
    assert!(cached_update_check().await.notices.is_empty());
}

/// The kept update notices no longer name an extension once it was updated.
#[laravel::test(app = connected)]
async fn an_update_notice_disappears_with_the_update(_app: Application) {
    assert_test_database().await;
    running_one().await;
    let _http = market(vec![banner("1.1")]).with(
        "market.example/api/v2/check-update",
        json!({ "status": "success", "data": [
            { "type": "Plugins", "key": "Banner", "version": "1.1", "platforms": ["rust"], "require_update_from": "" }
        ]}),
    );
    let service = service().await;
    let snapshot = service.active().current().await;
    let check = update_check(local_items(&snapshot), true).await;
    assert_eq!(check.due(&local_items(&snapshot), &[]).len(), 1);
    update("Banner").await.expect("update");
    let snapshot = service.active().current().await;
    let kept = update_check(local_items(&snapshot), false).await;
    assert!(kept.due(&local_items(&snapshot), &[]).is_empty());
}
