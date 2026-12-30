//! Feature-Test: the marketplace is one publisher with several keys. Updates go on when it changes keys, even from
//! a key this binary no longer trusts; a key an administrator added never replaces what the marketplace published,
//! nor the other way round; an administrator can block a marketplace key at once.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-publisher-identity

mod support;

use gp247_core::plugin_manager::application::lifecycle::PackageSource;
use gp247_core::plugin_manager::application::records::EXTENSION_TABLE;
use gp247_core::plugin_manager::application::trusted_keys::{KeySource, load_trusted_keys};
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use laravel::db::{self, col, values};
use laravel::testing::prelude::*;
use support::extension_packages::{Package, refusal_codes, service};
use support::online_market::{
    Offer, connected, install, install_and_approve, main_key, market, operator, reserve_key, retired_key, running,
    stranger_key, update,
};

/// Plugin `Banner` at `version`, signed with `key`.
fn banner(version: &str, key: &gp247_core::plugin_manager::application::signing::KeyFiles) -> Offer {
    Offer::of(Package::plugin("Banner", version), key)
}

/// Runs version 1.0 signed with the main key.
async fn running_one() {
    let _http = market(vec![banner("1.0", main_key())]);
    install_and_approve("Banner").await;
}

/// Uploads plugin `Banner` at `version` signed with `key`.
async fn upload(
    version: &str,
    key: &gp247_core::plugin_manager::application::signing::KeyFiles,
) -> gp247_core::plugin_manager::application::lifecycle::LifecycleResult<
    gp247_core::plugin_manager::application::lifecycle::Staged,
> {
    let dir = Package::plugin("Banner", version).build();
    Offer::of_directory(&dir, key);
    service().await.stage(PackageSource::Directory(dir), &operator()).await
}

/// The marketplace may sign the next version with its other key, and go back.
#[laravel::test(app = connected)]
async fn an_update_signed_with_the_other_marketplace_key_is_accepted(_app: Application) {
    assert_test_database().await;
    running_one().await;
    {
        let _http = market(vec![banner("1.1", reserve_key())]);
        update("Banner").await.expect("update signed with the reserve key");
    }
    let _http = market(vec![banner("1.2", main_key())]);
    update("Banner").await.expect("update signed with the main key");
    assert_eq!(running("Banner").await.as_deref(), Some("1.2"));
}

/// What was signed with a key the marketplace retired still gets updates; the retired key itself vouches for
/// nothing and cannot be trusted again.
#[laravel::test(app = connected)]
async fn a_retired_key_keeps_its_updates_but_signs_nothing_new(_app: Application) {
    assert_test_database().await;
    running_one().await;
    db::table(EXTENSION_TABLE)
        .filter(col("key").eq("Banner"))
        .update(values! { key_id: retired_key().key_id.as_str() })
        .await
        .expect("installed before the key was retired");
    {
        let _http = market(vec![banner("1.1", retired_key())]);
        assert_eq!(
            refusal_codes(&update("Banner").await),
            [ProblemCode::SignatureUntrusted]
        );
    }
    let _http = market(vec![banner("1.1", reserve_key())]);
    update("Banner").await.expect("update signed with the reserve key");
    assert_eq!(running("Banner").await.as_deref(), Some("1.1"));
    let again = service()
        .await
        .add_key(&retired_key().public_key, "again", &operator())
        .await;
    assert_eq!(refusal_codes(&again), [ProblemCode::SignatureUntrusted]);
}

/// An administrator who sees a marketplace key leaked blocks it at once: what it signs is refused, what the other
/// key signs still updates.
#[laravel::test(app = connected)]
async fn a_marketplace_key_can_be_blocked_from_the_site(_app: Application) {
    assert_test_database().await;
    running_one().await;
    service()
        .await
        .revoke_key(&main_key().key_id, &operator())
        .await
        .expect("block the key");
    let keys = load_trusted_keys().await.expect("keys");
    let blocked = keys.find(&main_key().key_id).expect("still listed");
    assert!(blocked.revoked && blocked.source == KeySource::Marketplace);
    {
        let _http = market(vec![banner("1.1", main_key())]);
        assert_eq!(
            refusal_codes(&update("Banner").await),
            [ProblemCode::SignatureUntrusted]
        );
    }
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"), "what runs goes on");
    let _http = market(vec![banner("1.1", reserve_key())]);
    update("Banner").await.expect("update signed with the reserve key");
    assert_eq!(
        refusal_codes(&service().await.revoke_key(&main_key().key_id, &operator()).await),
        [ProblemCode::NotFound]
    );
}

/// A developer's key does not replace what the marketplace published, and the marketplace does not replace what a
/// developer published.
#[laravel::test(app = connected)]
async fn publishers_do_not_replace_each_other(_app: Application) {
    assert_test_database().await;
    service()
        .await
        .add_key(&stranger_key().public_key, "a developer", &operator())
        .await
        .expect("trust the developer");
    running_one().await;
    assert_eq!(
        refusal_codes(&upload("1.1", stranger_key()).await),
        [ProblemCode::SignerChanged]
    );
    service()
        .await
        .uninstall(ExtensionGroup::Plugins, "Banner", &operator())
        .await
        .expect("uninstall");
    let staged = upload("1.0", stranger_key()).await.expect("upload");
    service()
        .await
        .approve(staged.group, "Banner", &staged.permissions_hash, &operator())
        .await
        .expect("approve");
    let _http = market(vec![banner("1.1", main_key())]);
    assert_eq!(refusal_codes(&install("Banner").await), [ProblemCode::SignerChanged]);
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
}

/// The doctor names what runs on a key the marketplace retired.
#[laravel::test(app = connected)]
async fn the_doctor_names_what_a_retired_key_signed(app: Application) {
    assert_test_database().await;
    running_one().await;
    db::table(EXTENSION_TABLE)
        .filter(col("key").eq("Banner"))
        .update(values! { key_id: retired_key().key_id.as_str() })
        .await
        .expect("installed before the key was retired");
    let doctor = app.command_args(vec!["gp247:doctor", "--json"]).await;
    assert!(doctor.output().contains(&retired_key().key_id), "{}", doctor.output());
}
