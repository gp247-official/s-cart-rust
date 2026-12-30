//! Feature-Test: the Attribute groups screen — an administrator adds a group shown as radio buttons or a select,
//! only those two kinds are accepted, and deleting a group deletes the product variants of it (as S-Cart PHP).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-002
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, owner};

const GROUPS: &str = "/gp247_admin/attribute_group";

/// Id and kind of the group named `name`.
async fn stored(name: &str) -> Option<(i32, String)> {
    #[derive(db::FromRow)]
    struct Row {
        id: i32,
        kind: String,
    }
    db::query!("SELECT id, type AS kind FROM gp247_shop_attribute_group WHERE name = {name}")
        .select_as::<Row>()
        .await
        .expect("select group")
        .into_iter()
        .next()
        .map(|row| (row.id, row.kind))
}

/// A new group defaults to radio buttons and opens on the list.
#[laravel::test(app = create)]
async fn an_administrator_adds_a_variant_group(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(GROUPS)
        .acting_as(&owner)
        .json(json!({ "name": "Color" }))
        .await
        .assert_redirect();
    app.post(GROUPS)
        .acting_as(&owner)
        .json(json!({ "name": "Size", "type": "select" }))
        .await
        .assert_redirect();
    assert_eq!(stored("Color").await.unwrap().1, "radio");
    let (size, kind) = stored("Size").await.unwrap();
    assert_eq!(kind, "select");

    let page = app
        .get(format!("{GROUPS}?edit={size}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::catalog/AttributeGroups");
    page.equals("editing.type", "select").has_count("rows.data", 2);
}

/// A kind other than radio or select, or an empty name, is refused.
#[laravel::test(app = create)]
async fn an_unknown_kind_or_an_empty_name_is_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(GROUPS)
        .acting_as(&owner)
        .json(json!({ "name": " ", "type": "checkbox" }))
        .await
        .assert_invalid(&["name", "type"]);
}

/// Deleting a group deletes the variants products had in it.
#[laravel::test(app = create)]
async fn deleting_a_group_deletes_its_product_variants(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(GROUPS)
        .acting_as(&owner)
        .json(json!({ "name": "Material" }))
        .await;
    let (id, _) = stored("Material").await.unwrap();
    db::query!(
        "INSERT INTO gp247_shop_product_attribute (name, attribute_group_id, product_id) VALUES ('Wool', {id}, 'PRD-1')"
    )
    .insert()
    .await
    .unwrap();
    app.post(format!("{GROUPS}/{id}"))
        .acting_as(&owner)
        .json(json!({ "name": "Fabric", "type": "radio" }))
        .await
        .assert_redirect();
    assert!(stored("Fabric").await.is_some());

    app.post(format!("{GROUPS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [id.to_string()] }))
        .await
        .assert_redirect();
    assert!(stored("Fabric").await.is_none());
    let variants = db::query!("SELECT count(*) FROM gp247_shop_product_attribute WHERE attribute_group_id = {id}")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(variants, Some(0));
}
