//! Feature-Test: combos and groups — a combo lists products of its store with quantities, a group lists members,
//! and a list naming the product itself, a group, a product of another store, an unknown product or the same
//! product twice is refused field by field instead of failing (L4).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{create, owner};
use support::catalog::{ROOT, category, form, id_of, product, with};

const PRODUCTS: &str = "/gp247_admin/product";

/// A combo stores its components with quantities; editing it to list itself is refused.
#[laravel::test(app = create)]
async fn a_combo_lists_its_components_and_never_itself(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let shirt = product(ROOT, "SHIRT", 0).await;
    let hat = product(ROOT, "HAT", 0).await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("SET", &shirts),
            json!({
                "kind": "1",
                "build": [{ "product_id": shirt, "quantity": "2" }, { "product_id": hat, "quantity": "" }],
            }),
        ))
        .await
        .assert_redirect();
    let set = id_of("SET").await.unwrap();
    let parts = db::query!(
        "SELECT string_agg(product_id || 'x' || quantity::text, ',' ORDER BY product_id) FROM gp247_shop_product_build WHERE build_id = {set}"
    )
    .scalar::<String>()
    .await
    .unwrap();
    assert_eq!(parts.as_deref(), Some("PRD-HATx1.00,PRD-SHIRTx2.00"));

    app.post(format!("{PRODUCTS}/edit/{set}"))
        .acting_as(&owner)
        .json(with(
            form("SET", &shirts),
            json!({ "kind": "1", "build": [{ "product_id": set, "quantity": "1" }] }),
        ))
        .await
        .assert_invalid(&["composition.build.0.product_id"]);
}

/// Unknown, repeated, group, and other-store members are each refused on their line.
#[laravel::test(app = create)]
async fn bad_members_are_refused_on_their_line(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let shirt = product(ROOT, "SHIRT", 0).await;
    let bundle = product(ROOT, "BUNDLE", 2).await;
    let foreign = product("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B", "FOREIGN", 0).await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("BAD", &shirts),
            json!({
                "kind": "1",
                "build": [
                    { "product_id": shirt, "quantity": "1" },
                    { "product_id": shirt, "quantity": "1" },
                ],
            }),
        ))
        .await
        .assert_invalid(&["composition.build.1.product_id"]);
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("BAD", &shirts),
            json!({
                "kind": "1",
                "build": [
                    { "product_id": "PRD-NOPE", "quantity": "1" },
                    { "product_id": bundle, "quantity": "1" },
                    { "product_id": foreign, "quantity": "1" },
                ],
            }),
        ))
        .await
        .assert_invalid(&[
            "composition.build.0.product_id",
            "composition.build.1.product_id",
            "composition.build.2.product_id",
        ]);
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(form("BAD", &shirts), json!({ "kind": "1", "build": [] })))
        .await
        .assert_invalid(&["composition.build"]);
}

/// A group lists members and keeps no price or stock of its own.
#[laravel::test(app = create)]
async fn a_group_lists_members(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let red = product(ROOT, "RED", 0).await;
    let blue = product(ROOT, "BLUE", 0).await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("FAMILY", &shirts),
            json!({
                "kind": "2", "price": "999",
                "group": [{ "product_id": red }, { "product_id": blue }],
            }),
        ))
        .await
        .assert_redirect();
    let family = id_of("FAMILY").await.unwrap();
    let members = db::query!("SELECT count(*) FROM gp247_shop_product_group WHERE group_id = {family}")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(members, Some(2));
    let price = db::query!("SELECT price::text FROM gp247_shop_product WHERE id = {family}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(price.as_deref(), Some("0.00"), "a group sells nothing itself");

    let response = app
        .get(format!("{PRODUCTS}/search?q=re&except={family}"))
        .acting_as(&owner)
        .await;
    let found: serde_json::Value = response.assert_ok().json();
    assert_eq!(found.as_array().map(Vec::len), Some(1), "{found}");
}
