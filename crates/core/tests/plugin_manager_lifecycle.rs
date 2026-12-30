//! Feature-Test: the life of an installed extension — update, approval of new permissions, rollback, per-store
//! switches, uninstall, orphans and leftovers — through the one lifecycle service the screens and the command
//! line share.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-003
// @aidlc-story US-PLG-005
// @aidlc-story US-PLG-pre-change-hook
// @aidlc-story US-PLG-per-store-plugin-enable-list
// @aidlc-story US-PLG-active-requires-source
// @aidlc-story US-PLG-orphan-source-missing-notice
// @aidlc-story US-PLG-orphan-forget-registration
// @aidlc-story US-PLG-remove-not-installed
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events

mod support;

use std::fs;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::catalog::catalog;
use gp247_core::plugin_manager::application::events::{ExtensionChanged, ExtensionChanging};
use gp247_core::plugin_manager::application::lifecycle::{PackageSource, StagedStatus};
use gp247_core::plugin_manager::application::records::{Actor, find_record};
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::plugin_manager::domain::presence::Presence;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::{copy_dir, sign_as_other_publisher};
use laravel::event;
use laravel::testing::prelude::*;
use serde_json::json;
use support::extension_packages::{Package, log_of, refusal_codes, service};

const PLUGINS: ExtensionGroup = ExtensionGroup::Plugins;
/// Id of a second store.
const SECOND: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

/// Version of `key` running for the root store, if any.
async fn running(key: &str) -> Option<String> {
    let snapshot = service().await.active().current().await;
    snapshot
        .plugin(key, &StoreId::root())
        .map(|e| e.version.as_str().to_string())
}

/// Presence of `key` as the extension screen shows it.
async fn presence_of(key: &str) -> Option<Presence> {
    let lifecycle = service().await;
    catalog(lifecycle.active(), Some(PLUGINS))
        .await
        .expect("catalog")
        .into_iter()
        .find(|entry| entry.key == key)
        .and_then(|entry| entry.presence)
        .filter(|presence| *presence != Presence::Absent)
}

/// A new version with the same permissions runs at once; one asking for more waits for approval while the old
/// version keeps running, and runs once approved.
#[laravel::test(app = support::extension_packages::create)]
async fn an_update_runs_at_once_unless_it_asks_for_new_permissions(_app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    let same = Package::plugin("Banner", "1.1").stage().await.expect("stage 1.1");
    assert_eq!(same.status, StagedStatus::Activated);
    assert_eq!(running("Banner").await.as_deref(), Some("1.1"));

    let more = Package::plugin("Banner", "1.2")
        .file("lang/en.json", r#"{"ext.Banner.menu": "Banner"}"#)
        .manifest(|m| m["permissions"] = json!(["admin.menu", "admin.config", "storefront.blocks", "lang"]))
        .stage()
        .await
        .expect("stage 1.2");
    assert_eq!(more.status, StagedStatus::PendingApproval);
    assert_eq!(
        running("Banner").await.as_deref(),
        Some("1.1"),
        "the old version keeps running"
    );

    service()
        .await
        .approve(PLUGINS, "Banner", &more.permissions_hash, &Actor::cli())
        .await
        .expect("approve 1.2");
    assert_eq!(running("Banner").await.as_deref(), Some("1.2"));
}

/// A lower version, the same version again, or an update from a version older than `minUpdateFrom` allows are
/// refused and change nothing.
#[laravel::test(app = support::extension_packages::create)]
async fn downgrades_reinstalls_and_updates_from_too_old_a_version_are_refused(_app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.1").install().await;
    let lower = Package::plugin("Banner", "1.0").stage().await;
    assert_eq!(refusal_codes(&lower), [ProblemCode::DowngradeRefused]);
    let again = Package::plugin("Banner", "1.1").stage().await;
    assert_eq!(refusal_codes(&again), [ProblemCode::AlreadyInstalled]);
    let too_old = Package::plugin("Banner", "2.0")
        .manifest(|m| m["minUpdateFrom"] = "1.5".into())
        .stage()
        .await;
    assert_eq!(refusal_codes(&too_old), [ProblemCode::UpdateFromTooOld]);
    assert_eq!(running("Banner").await.as_deref(), Some("1.1"));
}

/// Rolling back returns to the previous version kept on disk.
#[laravel::test(app = support::extension_packages::create)]
async fn rolling_back_returns_to_the_previous_version(_app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    Package::plugin("Banner", "1.1").stage().await.expect("update");
    let version = service()
        .await
        .rollback(PLUGINS, "Banner", &Actor::cli())
        .await
        .expect("rollback");
    assert_eq!(version.as_str(), "1.0");
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
}

/// Updating, rolling back and uninstalling announce the change before making it, with both versions.
#[laravel::test(app = support::extension_packages::create)]
async fn every_change_is_announced_before_it_is_made(_app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    let events = event::fake();
    Package::plugin("Banner", "1.1").stage().await.expect("update");
    service()
        .await
        .rollback(PLUGINS, "Banner", &Actor::cli())
        .await
        .expect("rollback");
    service()
        .await
        .uninstall(PLUGINS, "Banner", &Actor::cli())
        .await
        .expect("uninstall");

    events.assert_dispatched_where::<ExtensionChanging>(|e| {
        e.action == "update" && e.from_version.as_deref() == Some("1.0") && e.to_version.as_deref() == Some("1.1")
    });
    events.assert_dispatched_where::<ExtensionChanging>(|e| {
        e.action == "rollback" && e.to_version.as_deref() == Some("1.0")
    });
    events.assert_dispatched_where::<ExtensionChanging>(|e| e.action == "uninstall" && e.key == "Banner");
    events.assert_dispatched_where::<ExtensionChanged>(|e| e.action == "uninstall" && e.key == "Banner");
}

/// A plugin scoped per store runs only in the stores it is enabled for; turning it off globally stops it
/// everywhere while its settings stay.
#[laravel::test(app = support::extension_packages::create)]
async fn a_store_scoped_plugin_runs_only_where_it_is_enabled(_app: Application) {
    assert_test_database().await;
    support::insert_store(SECOND, "second", "second.test").await;
    Package::plugin("Banner", "1.0").install().await;
    let lifecycle = service().await;
    let second = StoreId::parse(SECOND).expect("store id");
    lifecycle
        .set_enabled(PLUGINS, "Banner", Some(&second), false, &Actor::cli())
        .await
        .expect("disable in store 2");
    let snapshot = lifecycle.active().current().await;
    assert!(snapshot.plugin("Banner", &StoreId::root()).is_some());
    assert!(snapshot.plugin("Banner", &second).is_none());
    assert!(snapshot.partials(&second).is_empty());
    assert_eq!(snapshot.partials(&StoreId::root()).len(), 1);

    lifecycle
        .set_enabled(PLUGINS, "Banner", None, false, &Actor::cli())
        .await
        .expect("disable globally");
    assert!(
        lifecycle
            .active()
            .current()
            .await
            .plugin("Banner", &StoreId::root())
            .is_none()
    );
    assert_eq!(presence_of("Banner").await, Some(Presence::Installed));
}

/// Uninstalling removes the extension and its files; the log records each step.
#[laravel::test(app = support::extension_packages::create)]
async fn uninstalling_removes_the_extension_and_logs_each_step(_app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    let lifecycle = service().await;
    lifecycle
        .uninstall(PLUGINS, "Banner", &Actor::cli())
        .await
        .expect("uninstall");
    assert!(running("Banner").await.is_none());
    assert_eq!(presence_of("Banner").await, None);
    assert!(!lifecycle.config().plugin_dir().join("Banner").exists());
    let actions: Vec<String> = log_of("Banner")
        .await
        .into_iter()
        .map(|(action, _, _)| action)
        .collect();
    assert_eq!(actions, ["staged", "approved", "uninstalled"]);
}

/// An extension whose version directory disappeared does not run and shows as an orphan; installing it again
/// is refused until its registration is forgotten.
#[laravel::test(app = support::extension_packages::create)]
async fn an_extension_whose_files_vanished_is_an_orphan_until_forgotten(_app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    let lifecycle = service().await;
    fs::remove_dir_all(lifecycle.config().plugin_dir().join("Banner")).expect("remove files");
    lifecycle.active().expire();
    assert!(running("Banner").await.is_none(), "runs without its files");
    assert_eq!(presence_of("Banner").await, Some(Presence::Orphan));

    let again = Package::plugin("Banner", "1.1").stage().await;
    assert_eq!(refusal_codes(&again), [ProblemCode::OrphanSourceMissing]);
    let notice = again.unwrap_err().to_string();
    for part in ["Banner", "data version 1.0", "1.0", "gp247:ext-forget plugin Banner"] {
        assert!(notice.contains(part), "the notice does not say {part:?}: {notice}");
    }
    lifecycle
        .forget(PLUGINS, "Banner", &Actor::cli())
        .await
        .expect("forget");
    assert_eq!(presence_of("Banner").await, None);
    Package::plugin("Banner", "1.1")
        .stage()
        .await
        .expect("install after forgetting");
}

/// A folder copied into the storage by hand is not served; uninstalling it is refused (purge is the way) and
/// purging removes it.
#[laravel::test(app = support::extension_packages::create)]
async fn a_folder_copied_by_hand_is_not_served_and_must_be_purged(_app: Application) {
    assert_test_database().await;
    let package = Package::plugin("Banner", "1.0").signed().await;
    let lifecycle = service().await;
    copy_dir(&package, &lifecycle.config().plugin_dir().join("Banner").join("1.0"));
    lifecycle.active().expire();
    assert!(running("Banner").await.is_none());
    assert_eq!(presence_of("Banner").await, Some(Presence::LocalOnly));

    let uninstall = lifecycle.uninstall(PLUGINS, "Banner", &Actor::cli()).await;
    assert_eq!(refusal_codes(&uninstall), [ProblemCode::NotInstalledUsePurge]);
    lifecycle.purge(PLUGINS, "Banner", &Actor::cli()).await.expect("purge");
    assert!(!lifecycle.config().plugin_dir().join("Banner").exists());
}

/// A folder copied by hand can be adopted: it goes through the same checks as an upload and waits for approval.
#[laravel::test(app = support::extension_packages::create)]
async fn a_folder_copied_by_hand_can_be_adopted_after_the_same_checks(_app: Application) {
    assert_test_database().await;
    let package = Package::plugin("Banner", "1.0").signed().await;
    let lifecycle = service().await;
    copy_dir(&package, &lifecycle.config().plugin_dir().join("Banner").join("1.0"));
    let staged = lifecycle
        .adopt_local(PLUGINS, "Banner", "1.0", &Actor::cli())
        .await
        .expect("adopt");
    assert_eq!(staged.status, StagedStatus::PendingApproval);
    assert_eq!(presence_of("Banner").await, Some(Presence::PendingApproval));

    lifecycle
        .reject_pending(PLUGINS, "Banner", &Actor::cli())
        .await
        .expect("reject");
    assert_eq!(presence_of("Banner").await, None);
}

/// A version waiting for approval cannot be approved once the key that signed it is revoked.
#[laravel::test(app = support::extension_packages::create)]
async fn a_pending_version_cannot_be_approved_once_its_signing_key_is_revoked(_app: Application) {
    assert_test_database().await;
    let staged = Package::plugin("Banner", "1.0").stage().await.expect("stage");
    let lifecycle = service().await;
    let signer = find_record(PLUGINS, "Banner")
        .await
        .expect("record")
        .and_then(|record| record.pending_key_id)
        .expect("signer of the pending version");
    lifecycle.revoke_key(&signer, &Actor::cli()).await.expect("revoke");
    let result = lifecycle
        .approve(PLUGINS, "Banner", &staged.permissions_hash, &Actor::cli())
        .await;
    assert_eq!(refusal_codes(&result), [ProblemCode::SignatureUntrusted]);
    assert_eq!(running("Banner").await, None);
}

/// An update signed by another trusted publisher than the running version is refused; the running version
/// goes on.
#[laravel::test(app = support::extension_packages::create)]
async fn an_update_signed_by_another_publisher_is_refused(_app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    let update = Package::plugin("Banner", "1.1").build();
    let other = sign_as_other_publisher(&update).await;
    let result = service()
        .await
        .stage(PackageSource::Directory(update), &Actor::cli())
        .await;
    assert_eq!(refusal_codes(&result), [ProblemCode::SignerChanged]);
    assert!(result.unwrap_err().to_string().contains(&other));
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
}

/// Forgetting is only for orphans: an extension that still has its files is uninstalled instead, and one that
/// was never registered is not found; nothing is removed.
#[laravel::test(app = support::extension_packages::create)]
async fn forgetting_an_extension_with_its_files_or_never_registered_is_refused(_app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    let lifecycle = service().await;
    let installed = lifecycle.forget(PLUGINS, "Banner", &Actor::cli()).await;
    assert_eq!(refusal_codes(&installed), [ProblemCode::NotOrphanUseUninstall]);
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
    let unknown = lifecycle.forget(PLUGINS, "Nobody", &Actor::cli()).await;
    assert_eq!(refusal_codes(&unknown), [ProblemCode::NotFound]);
}
