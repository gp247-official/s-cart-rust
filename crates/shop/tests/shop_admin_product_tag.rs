//! Feature-Test: product tags — tags are shared by the whole site, their alias is unique and comes from the name,
//! the screen shows how many products carry each, deleting a tag takes it off products without deleting them, and
//! typed tag names find the existing tag by its alias instead of creating a duplicate.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-tag-manager
// @aidlc-story US-SADM-product-tag-input
// @aidlc-adr ADR-shop-admin-catalog-store-integrity

mod support;

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::product_tag::{TagInput, find_or_create, save};
use gp247_shop::shop_admin::domain::problems::CatalogRule;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, owner};

const TAGS: &str = "/gp247_admin/product_tag";

/// Id, alias and store of the tag named `name`.
async fn stored(name: &str) -> Option<(i32, String, String)> {
    #[derive(db::FromRow)]
    struct Row {
        id: i32,
        alias: String,
        store_id: String,
    }
    db::query!("SELECT id, alias, store_id FROM gp247_shop_product_tag WHERE name = {name}")
        .select_as::<Row>()
        .await
        .expect("select tag")
        .into_iter()
        .next()
        .map(|row| (row.id, row.alias, row.store_id))
}

/// A tag added on the screen gets its alias from the name, belongs to the whole site and shows its product count.
#[laravel::test(app = create)]
async fn an_administrator_adds_a_site_wide_tag_and_sees_how_many_products_carry_it(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(TAGS)
        .acting_as(&owner)
        .json(json!({ "name": "Hàng Mới Về", "sort": "1", "status": "1" }))
        .await
        .assert_redirect();
    let (id, alias, store) = stored("Hàng Mới Về").await.expect("tag saved");
    assert_eq!((alias.as_str(), store.as_str()), ("hang-moi-ve", "1"));
    db::query!("INSERT INTO gp247_shop_product_tag_pivot (product_id, tag_id) VALUES ('PRD-1', {id}), ('PRD-2', {id})")
        .insert()
        .await
        .unwrap();

    let page = app
        .get(format!("{TAGS}?edit={id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::catalog/ProductTags");
    page.equals("editing.products", 2).equals("rootOnly", false);
}

/// Renaming a tag keeps its products and takes the new alias.
#[laravel::test(app = create)]
async fn an_administrator_renames_a_tag(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(TAGS)
        .acting_as(&owner)
        .json(json!({ "name": "Winter", "sort": "0" }))
        .await;
    let (id, _, _) = stored("Winter").await.unwrap();
    app.post(format!("{TAGS}/{id}"))
        .acting_as(&owner)
        .json(json!({ "name": "Winter Sale", "alias": "", "sort": "2", "status": "0" }))
        .await
        .assert_redirect();
    let (same, alias, _) = stored("Winter Sale").await.expect("renamed");
    assert_eq!((same, alias.as_str()), (id, "winter-sale"));
    app.post(format!("{TAGS}/999999"))
        .acting_as(&owner)
        .json(json!({ "name": "Nobody", "sort": "0" }))
        .await
        .assert_not_found();
}

/// An alias another tag uses is refused, whatever its case or spacing.
#[laravel::test(app = create)]
async fn a_tag_alias_already_used_is_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(TAGS)
        .acting_as(&owner)
        .json(json!({ "name": "Sale", "sort": "0" }))
        .await;
    app.post(TAGS)
        .acting_as(&owner)
        .json(json!({ "name": "Other", "alias": " SALE ", "sort": "0" }))
        .await
        .assert_invalid(&["alias"]);
}

/// Deleting a tag takes it off its products and keeps the products.
#[laravel::test(app = create)]
async fn deleting_a_tag_takes_it_off_products_without_deleting_them(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(TAGS)
        .acting_as(&owner)
        .json(json!({ "name": "Old", "sort": "0" }))
        .await;
    let (id, _, _) = stored("Old").await.unwrap();
    db::query!("INSERT INTO gp247_shop_product (id, sku, alias) VALUES ('PRD-T', 'PT', 'pt')")
        .insert()
        .await
        .unwrap();
    db::query!("INSERT INTO gp247_shop_product_tag_pivot (product_id, tag_id) VALUES ('PRD-T', {id})")
        .insert()
        .await
        .unwrap();

    app.post(format!("{TAGS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [id.to_string()] }))
        .await
        .assert_redirect();
    assert!(stored("Old").await.is_none());
    let links = db::query!("SELECT count(*) FROM gp247_shop_product_tag_pivot WHERE tag_id = {id}")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(links, Some(0));
    let product = db::query!("SELECT count(*) FROM gp247_shop_product WHERE id = 'PRD-T'")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(product, Some(1));
}

/// Typed tag names resolve to the tag with the same alias, new names become active tags, empty fragments are
/// dropped, and an administrator of a store other than the root cannot manage tags.
#[laravel::test(app = create)]
async fn typed_tags_reuse_existing_aliases_and_only_the_root_store_manages_tags(_app: Application) {
    assert_test_database().await;
    let _ = owner().await;
    let root = WriteContext::admin(StoreId::root(), "AU-owner", true);
    let input = |name: &str| TagInput {
        name: name.into(),
        sort: "0".into(),
        status: "1".into(),
        ..TagInput::default()
    };
    let existing: i32 = save(&root, None, &input("New Arrival"))
        .await
        .unwrap()
        .unwrap()
        .parse()
        .unwrap();

    let ids = find_or_create("new arrival, Summer, , ###, SUMMER").await.unwrap();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_eq!(ids[0], existing);
    assert_eq!(stored("Summer").await.unwrap().1, "summer");

    let store = StoreId::parse("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V").unwrap();
    let store_admin = WriteContext::admin(store, "AU-owner", false);
    let refused = save(&store_admin, None, &input("Mine")).await.unwrap().unwrap_err();
    assert_eq!(refused[0].rule, CatalogRule::RootOnly);
}
