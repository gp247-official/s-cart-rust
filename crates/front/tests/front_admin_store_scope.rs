//! Feature-Test: front content belongs to exactly one store (US-FADM-store-single-owner). The admin shell binds a
//! store administrator's scope through the multi-store seam (`AdminStore::of_many`); until the multi-store plugin
//! exists the HTTP middleware always works on the root store, so these cases drive the services with that scope as
//! the handlers do: a record of another store is not found, a delete skips it, new content goes to the scope's
//! store, related drop-downs list the same store only, and the store of a record never changes.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-store-content-assignment

mod support;

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_front::front_admin::application::{banners, code_groups, links, pages};
use laravel::db;
use laravel::testing::prelude::*;
use support::admin::{OTHER_STORE, create, ensure_store, owner};

/// The scope of an administrator of [`OTHER_STORE`].
fn store_admin() -> AdminStore {
    AdminStore::of_many(StoreId::parse(OTHER_STORE).unwrap())
}

/// One record of each kind for the root store.
async fn seed_root_content() {
    db::query!("INSERT INTO gp247_front_banner (id, name, type, status, sort, store_id) VALUES ('BN-B7-ROOT', 'Root banner', '', 1, 0, '1')")
        .insert()
        .await
        .unwrap();
    db::query!("INSERT INTO gp247_front_banner_type (code, name, store_id) VALUES ('b7-root-type', 'Root type', '1')")
        .insert()
        .await
        .unwrap();
    db::query!("INSERT INTO gp247_front_link_group (code, name, store_id) VALUES ('b7-root-group', 'Root group', '1')")
        .insert()
        .await
        .unwrap();
    db::query!(r#"INSERT INTO gp247_front_link (id, name, url, target, "group", status, sort, store_id) VALUES ('LK-B7-ROOT', 'Root link', '/', '_self', 'b7-root-group', 1, 0, '1')"#)
        .insert()
        .await
        .unwrap();
    db::query!("INSERT INTO gp247_front_page (id, alias, status, store_id) VALUES ('PG-B7-ROOT', 'b7-root', 1, '1')")
        .insert()
        .await
        .unwrap();
}

/// A store administrator neither finds nor deletes content of another store, even by id.
#[laravel::test(app = create)]
async fn content_of_another_store_is_not_found_when_edited(app: Application) {
    assert_test_database().await;
    let _ = (&app, owner().await);
    ensure_store(OTHER_STORE, "b7-other").await;
    seed_root_content().await;
    let scope = store_admin();
    let filter = scope.record_filter().cloned();
    assert!(banners::find("BN-B7-ROOT", &filter).await.unwrap().is_none());
    assert!(links::find("LK-B7-ROOT", &filter).await.unwrap().is_none());
    assert!(pages::find("PG-B7-ROOT", &filter, "en").await.unwrap().is_none());
    let type_id = db::query!("SELECT id::text FROM gp247_front_banner_type WHERE code = 'b7-root-type'")
        .scalar::<String>()
        .await
        .unwrap()
        .unwrap();
    assert!(
        code_groups::find(&code_groups::BANNER_TYPES, &type_id, &filter)
            .await
            .unwrap()
            .is_none()
    );

    assert_eq!(banners::delete(&["BN-B7-ROOT".into()], &filter).await.unwrap(), 0);
    assert_eq!(pages::delete(&["PG-B7-ROOT".into()], &filter).await.unwrap(), 0);
    assert_eq!(links::delete(&["LK-B7-ROOT".into()], &filter).await.unwrap(), 0);
    let banner_left = db::query!("SELECT count(*) FROM gp247_front_banner WHERE id = 'BN-B7-ROOT'")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(banner_left, Some(1));
}

/// New content goes to the store administrator's store, whatever store the form names, and refers only to rows
/// of that store.
#[laravel::test(app = create)]
async fn new_content_is_assigned_to_the_admin_store(app: Application) {
    assert_test_database().await;
    let _ = (&app, owner().await);
    ensure_store(OTHER_STORE, "b7-other").await;
    seed_root_content().await;
    let scope = store_admin();
    let store = scope.creation_store(Some("1")).unwrap();
    assert_eq!(store.as_str(), OTHER_STORE);

    let refused = banners::create(
        &store,
        &banners::BannerInput {
            name: "Mine".into(),
            kind: "b7-root-type".into(),
            target: "_self".into(),
            sort: "0".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(refused.is_err(), "a banner type of the root store is refused");

    let id = code_groups::create(
        &code_groups::BANNER_TYPES,
        &store,
        &code_groups::CodeInput {
            code: "b7-own-type".into(),
            name: "Own".into(),
        },
    )
    .await
    .unwrap()
    .unwrap();
    let owner_store = db::query!("SELECT store_id FROM gp247_front_banner_type WHERE id::text = {id}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(owner_store.as_deref(), Some(OTHER_STORE));
}

/// Drop-downs of a store list its own banner types and link groups only.
#[laravel::test(app = create)]
async fn related_dropdowns_list_only_records_of_the_same_store(app: Application) {
    assert_test_database().await;
    let _ = (&app, owner().await);
    ensure_store(OTHER_STORE, "b7-other").await;
    seed_root_content().await;
    let other = StoreId::parse(OTHER_STORE).unwrap();
    let types = code_groups::choices(&code_groups::BANNER_TYPES, &other).await.unwrap();
    assert!(types.iter().all(|choice| choice.value != "b7-root-type"));
    let groups = code_groups::choices(&code_groups::LINK_GROUPS, &other).await.unwrap();
    assert!(groups.iter().all(|choice| choice.value != "b7-root-group"));
    let root_types = code_groups::choices(&code_groups::BANNER_TYPES, &StoreId::root())
        .await
        .unwrap();
    assert!(root_types.iter().any(|choice| choice.value == "b7-root-type"));
}

/// Saving a record changes its fields but never moves it to another store.
#[laravel::test(app = create)]
async fn the_store_of_a_record_never_changes_on_edit(app: Application) {
    assert_test_database().await;
    let _ = (&app, owner().await);
    seed_root_content().await;
    let current = banners::find("BN-B7-ROOT", &None).await.unwrap().unwrap();
    banners::update(
        &current,
        &StoreId::root(),
        &banners::BannerInput {
            name: "Renamed".into(),
            target: "_self".into(),
            sort: "1".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .unwrap();
    let after = banners::find("BN-B7-ROOT", &None).await.unwrap().unwrap();
    assert_eq!((after.name.as_deref(), after.store_id.as_str()), (Some("Renamed"), "1"));
}
