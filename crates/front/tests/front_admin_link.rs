//! Feature-Test: the Links and Link groups screens — a collection stores the PHP placeholders, a link only refers
//! to a group and a collection of its own store, and link groups are offered with their name and code.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-003
// @aidlc-story US-FADM-store-content-assignment
// @aidlc-story US-FADM-store-single-owner

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, OTHER_STORE, assert_front_page, create, ensure_store, owner};

/// Link row as stored.
#[derive(Debug, PartialEq, Eq, db::FromRow)]
struct Stored {
    id: String,
    url: Option<String>,
    target: String,
    group: String,
    kind: Option<String>,
    collection_id: Option<String>,
    module: Option<String>,
    store_id: String,
}

/// The link named `name`.
async fn stored(name: &str) -> Option<Stored> {
    db::query!(r#"SELECT id, url, target, "group", "type" AS kind, collection_id, module, store_id FROM gp247_front_link WHERE name = {name}"#)
        .select_as::<Stored>()
        .await
        .expect("select link")
        .into_iter()
        .next()
}

/// Link group `code` of `store`.
async fn insert_group(code: &str, store: &str) {
    db::query!("INSERT INTO gp247_front_link_group (code, name, store_id) VALUES ({code}, {code}, {store})")
        .insert()
        .await
        .expect("insert link group");
}

/// A collection is saved with `url = collection`, `target = _self` and no parent; a link may sit in it.
#[laravel::test(app = create)]
async fn a_collection_link_stores_the_php_placeholders(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    insert_group("b7-menu", "1").await;
    app.post(format!("{ADMIN}/link"))
        .acting_as(&owner)
        .json(json!({ "name": "B7 Shop", "type": "collection", "url": "/ignored", "target": "_blank", "collection_id": "x", "group": "b7-menu", "sort": "1", "status": "1" }))
        .await
        .assert_redirect();
    let collection = stored("B7 Shop").await.expect("collection saved");
    assert_eq!(collection.url.as_deref(), Some("collection"));
    assert_eq!(collection.target, "_self");
    assert_eq!(collection.kind.as_deref(), Some("collection"));
    assert_eq!(
        (
            collection.collection_id,
            collection.module,
            collection.store_id.as_str()
        ),
        (None, None, "1")
    );

    app.post(format!("{ADMIN}/link"))
        .acting_as(&owner)
        .json(json!({ "name": "B7 Shoes", "type": "", "url": "/shoes", "target": "_self", "collection_id": collection.id, "group": "b7-menu", "sort": "2", "status": "1" }))
        .await
        .assert_redirect();
    let child = stored("B7 Shoes").await.unwrap();
    assert_eq!(child.collection_id.as_deref(), Some(collection.id.as_str()));
    assert_eq!(child.kind.as_deref(), Some(""));

    let page = app
        .get(format!("{ADMIN}/link?edit={}", child.id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&page, "front::link/Index");
    page.equals("editing.collectionName", "B7 Shop");
}

/// A group or a collection of another store, a missing address and a bad target are refused.
#[laravel::test(app = create)]
async fn a_link_rejects_a_group_or_collection_of_another_store(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    ensure_store(OTHER_STORE, "b7-other").await;
    insert_group("b7-foreign", OTHER_STORE).await;
    let foreign = "LNK-B7-FOREIGN";
    db::query!(r#"INSERT INTO gp247_front_link (id, name, url, target, "group", "type", status, sort, store_id) VALUES ({foreign}, 'Foreign', 'collection', '_self', 'b7-foreign', 'collection', 1, 0, {OTHER_STORE})"#)
        .insert()
        .await
        .unwrap();
    app.post(format!("{ADMIN}/link"))
        .acting_as(&owner)
        .json(json!({ "name": "B7 Bad", "url": "", "target": "_top", "collection_id": foreign, "group": "b7-foreign", "sort": "0" }))
        .await
        .assert_invalid(&["url", "target", "collection_id", "group"]);
    assert!(stored("B7 Bad").await.is_none());
}

/// Link groups list with their code, open on edit, and are offered to the link form as "name (code)" values.
#[laravel::test(app = create)]
async fn link_groups_are_listed_with_name_and_code(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(format!("{ADMIN}/link_group"))
        .acting_as(&owner)
        .json(json!({ "code": "B7 Footer Menu", "name": "Footer" }))
        .await
        .assert_redirect();
    let page = app
        .get(format!("{ADMIN}/link_group?q=b7-footer"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&page, "front::link_group/Index");
    page.has_count("rows.data", 1)
        .equals("rows.data.0.code", "b7-footer-menu");
    let groups = app
        .get(format!("{ADMIN}/link"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    let offered = serde_json::to_string(&groups.page().props["groups"]).unwrap();
    assert!(
        offered.contains("\"value\":\"b7-footer-menu\"") && offered.contains("\"name\":\"Footer\""),
        "{offered}"
    );
}

/// The search box keeps the links whose name contains the keyword; a keyword nothing contains leaves the list empty.
#[laravel::test(app = create)]
async fn the_link_list_finds_links_by_name(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    insert_group("zq-menu", "1").await;
    for name in ["Zq Shoes", "Zq Hats"] {
        app.post(format!("{ADMIN}/link"))
            .acting_as(&owner)
            .json(json!({ "name": name, "type": "", "url": "/zq", "target": "_self", "group": "zq-menu", "sort": "0", "status": "1" }))
            .await
            .assert_redirect();
    }
    for (keyword, count) in [("shoes", 1), ("Zq%20", 2), ("nothing-like-it", 0)] {
        app.get(format!("{ADMIN}/link?q={keyword}"))
            .acting_as(&owner)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("rows.total", count);
    }
}

/// Every store may own the codes a template looks up (`menu`, `footer`); one store cannot use a code twice.
#[laravel::test(app = create)]
async fn two_stores_may_use_the_same_link_group_code(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    ensure_store(OTHER_STORE, "b7-other").await;
    insert_group("b7-shared", OTHER_STORE).await;
    app.post(format!("{ADMIN}/link_group"))
        .acting_as(&owner)
        .json(json!({ "code": "b7-shared", "name": "Menu" }))
        .await
        .assert_redirect();
    app.post(format!("{ADMIN}/link_group"))
        .acting_as(&owner)
        .json(json!({ "code": "b7-shared", "name": "Menu again" }))
        .await
        .assert_invalid(&["code"]);
    let owners = db::query!("SELECT store_id FROM gp247_front_link_group WHERE code = 'b7-shared' ORDER BY store_id")
        .select_as::<String>()
        .await
        .unwrap();
    assert_eq!(owners, ["1", OTHER_STORE]);
}

/// A group keeps its own code when its name changes, may take a code only another store uses, and is refused a code
/// of its own store.
#[laravel::test(app = create)]
async fn a_link_group_is_renamed_within_the_codes_of_its_store(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    ensure_store(OTHER_STORE, "b7-other").await;
    insert_group("b7-top", "1").await;
    insert_group("b7-bottom", "1").await;
    insert_group("b7-elsewhere", OTHER_STORE).await;
    let id = db::query!("SELECT id::text FROM gp247_front_link_group WHERE code = 'b7-top'")
        .scalar::<String>()
        .await
        .unwrap()
        .expect("group id");
    let url = format!("{ADMIN}/link_group/{id}");

    app.post(&url)
        .acting_as(&owner)
        .json(json!({ "code": "b7-top", "name": "Top menu" }))
        .await
        .assert_redirect();
    app.post(&url)
        .acting_as(&owner)
        .json(json!({ "code": "b7-bottom", "name": "Top menu" }))
        .await
        .assert_invalid(&["code"]);
    app.post(&url)
        .acting_as(&owner)
        .json(json!({ "code": "b7-elsewhere", "name": "Shared code" }))
        .await
        .assert_redirect();
    let saved =
        db::query!("SELECT code || '/' || name || '/' || store_id FROM gp247_front_link_group WHERE id::text = {id}")
            .scalar::<String>()
            .await
            .unwrap();
    assert_eq!(saved.as_deref(), Some("b7-elsewhere/Shared code/1"));
}
