//! Feature-Test: the Brands screen — an administrator adds and edits brands whose URL alias comes from the name,
//! bad input is refused field by field, a deleted brand leaves its products untouched, and an administrator
//! without the permission cannot open or change the screen.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-007
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{admin, assert_shop_page, create, owner};

const BRANDS: &str = "/gp247_admin/brand";

/// Brand row as stored.
#[derive(Debug, PartialEq, Eq, db::FromRow)]
struct Stored {
    id: String,
    alias: String,
    url: Option<String>,
    sort: i32,
    status: i16,
    store_id: String,
}

/// The brand named `name`.
async fn stored(name: &str) -> Option<Stored> {
    db::query!("SELECT id, alias, url, sort, status, store_id FROM gp247_shop_brand WHERE name = {name}")
        .select_as::<Stored>()
        .await
        .expect("select brand")
        .into_iter()
        .next()
}

/// A new brand gets its alias from its name, belongs to the store and opens on the list.
#[laravel::test(app = create)]
async fn an_administrator_adds_a_brand_whose_alias_comes_from_its_name(app: Application) {
    assert_test_database().await;
    let owner = owner().await;

    app.post(BRANDS)
        .acting_as(&owner)
        .json(json!({ "name": " Thời Trang Việt ", "image": "/data/brand/viet.png", "url": "https://viet.example", "sort": "3", "status": "1" }))
        .await
        .assert_redirect();

    let brand = stored("Thời Trang Việt").await.expect("brand saved");
    assert_eq!(brand.alias, "thoi-trang-viet");
    assert_eq!((brand.sort, brand.status, brand.store_id.as_str()), (3, 1, "1"));

    let page = app
        .get(format!("{BRANDS}?edit={}", brand.id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::catalog/Brands");
    page.has_count("rows.data", 1)
        .equals("editing.alias", "thoi-trang-viet");
}

/// An alias already used, a missing image and a link that is not a web address are refused together.
#[laravel::test(app = create)]
async fn a_used_alias_a_missing_image_and_a_bad_link_are_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(BRANDS)
        .acting_as(&owner)
        .json(json!({ "name": "Acme", "image": "/a.png", "sort": "0", "status": "1" }))
        .await
        .assert_redirect();

    app.post(BRANDS)
        .acting_as(&owner)
        .json(json!({ "name": "Other", "alias": "ACME", "image": "", "url": "javascript:alert(1)", "sort": "-1" }))
        .await
        .assert_invalid(&["alias", "image", "url", "sort"]);
}

/// Editing keeps the store and saves the new values.
#[laravel::test(app = create)]
async fn an_administrator_edits_a_brand(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(BRANDS)
        .acting_as(&owner)
        .json(json!({ "name": "Old", "image": "/a.png", "sort": "0", "status": "1" }))
        .await;
    let id = stored("Old").await.unwrap().id;

    app.post(format!("{BRANDS}/{id}"))
        .acting_as(&owner)
        .json(json!({ "name": "New", "alias": "new-name", "image": "/b.png", "sort": "2", "status": "0" }))
        .await
        .assert_redirect();

    let brand = stored("New").await.expect("renamed");
    assert_eq!(
        (brand.id.as_str(), brand.alias.as_str(), brand.status),
        (id.as_str(), "new-name", 0)
    );
    app.post(format!("{BRANDS}/unknown-id"))
        .acting_as(&owner)
        .json(json!({ "name": "X", "image": "/b.png", "sort": "0" }))
        .await
        .assert_not_found();
}

/// Deleting a brand removes it only; products keep their brand reference, as in S-Cart PHP.
#[laravel::test(app = create)]
async fn deleting_a_brand_leaves_its_products_in_place(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(BRANDS)
        .acting_as(&owner)
        .json(json!({ "name": "Gone", "image": "/a.png", "sort": "0", "status": "1" }))
        .await;
    let id = stored("Gone").await.unwrap().id;
    db::query!("INSERT INTO gp247_shop_product (id, sku, alias, brand_id) VALUES ('PRD-1', 'P1', 'p1', {id})")
        .insert()
        .await
        .unwrap();

    app.post(format!("{BRANDS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [id.clone(), "not-a-brand"] }))
        .await
        .assert_redirect();

    assert!(stored("Gone").await.is_none());
    let brand_id = db::query!("SELECT brand_id FROM gp247_shop_product WHERE id = 'PRD-1'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(brand_id, Some(id));
}

/// An administrator without a role neither opens nor changes the screen.
#[laravel::test(app = create)]
async fn an_administrator_without_the_permission_cannot_open_or_change_brands(app: Application) {
    assert_test_database().await;
    let clerk = admin("clerk", None).await;
    app.get(BRANDS).acting_as(&clerk).await.assert_forbidden();
    app.post(BRANDS)
        .acting_as(&clerk)
        .json(json!({ "name": "Sneaky", "image": "/a.png", "sort": "0" }))
        .await
        .assert_forbidden();
    assert!(stored("Sneaky").await.is_none());
}
