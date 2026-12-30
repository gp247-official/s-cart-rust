//! Feature-Test: a product field switched off in the shop configuration is neither checked nor written — the stock
//! changed by orders survives an admin save, a price typed wrong is ignored, and variants, promotion and tags kept
//! from before stay (including the five fields S-Cart PHP only hid — Q-B).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-field-config-scope
// @aidlc-story US-SADM-product-tag-config
// @aidlc-story US-SADM-001
// @aidlc-adr ADR-shop-admin-product-field-gates

mod support;

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{create, owner};
use support::catalog::{ROOT, category, form, id_of, with};

const PRODUCTS: &str = "/gp247_admin/product";

/// Turns the switches `keys` off site-wide.
async fn switch_off(keys: &[&str]) {
    for &key in keys {
        db::query!("UPDATE gp247_admin_config SET value = '0' WHERE key = {key} AND store_id = '0'")
            .update()
            .await
            .expect("switch off");
    }
    laravel::resolve::<CoreConfigRepository>()
        .await
        .unwrap()
        .invalidate(&StoreId::global())
        .await
        .unwrap();
}

/// A column of product `id` as text.
async fn column(id: &str, sql: &'static str) -> String {
    let value = match sql {
        "stock" => {
            db::query!("SELECT stock::text FROM gp247_shop_product WHERE id = {id}")
                .scalar::<String>()
                .await
        }
        "price" => {
            db::query!("SELECT price::text FROM gp247_shop_product WHERE id = {id}")
                .scalar::<String>()
                .await
        }
        "weight" => {
            db::query!("SELECT weight::text FROM gp247_shop_product WHERE id = {id}")
                .scalar::<String>()
                .await
        }
        "parts" => {
            db::query!(
                "SELECT (SELECT count(*) FROM gp247_shop_product_attribute WHERE product_id = {id})::text || '/' ||
                    (SELECT count(*) FROM gp247_shop_product_promotion WHERE product_id = {id})::text || '/' ||
                    (SELECT count(*) FROM gp247_shop_product_tag_pivot WHERE product_id = {id})::text"
            )
            .scalar::<String>()
            .await
        }
        _ => panic!("unknown column"),
    };
    value.expect("read").expect("value")
}

/// With stock, price, weight, variants, promotion and tags switched off, an admin save keeps their stored values.
#[laravel::test(app = create)]
async fn switched_off_fields_keep_their_stored_values(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let color = support::catalog::attribute_group(ROOT, "Color").await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("GATED", &shirts),
            json!({
                "weight": "2", "variants": [{ "attribute_group_id": color, "name": "Red" }],
                "promotion_use": "1", "promotion": { "price": "50" }, "tags": "Kept",
            }),
        ))
        .await
        .assert_redirect();
    let id = id_of("GATED").await.unwrap();
    db::query!("UPDATE gp247_shop_product SET stock = 7 WHERE id = {id}")
        .update()
        .await
        .unwrap();
    switch_off(&[
        "product_stock",
        "product_price",
        "product_weight",
        "product_attribute",
        "product_promotion",
        "product_tags",
    ])
    .await;

    app.post(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .json(with(
            form("GATED", &shirts),
            json!({ "stock": "-99", "price": "not a number", "weight": "x", "tags": "" }),
        ))
        .await
        .assert_redirect();

    assert_eq!(column(&id, "stock").await, "7.00", "orders' stock survives");
    assert_eq!(column(&id, "price").await, "100.00");
    assert_eq!(column(&id, "weight").await, "2.00");
    assert_eq!(
        column(&id, "parts").await,
        "1/1/1",
        "variants, promotion and tags untouched"
    );
}

/// A product created with fields switched off gets the column defaults; the form is told which fields show.
#[laravel::test(app = create)]
async fn a_new_product_takes_defaults_for_switched_off_fields(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    switch_off(&["product_stock", "product_kind", "product_type"]).await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(form("NEW", &shirts), json!({ "stock": "50", "kind": "2" })))
        .await
        .assert_redirect();
    let id = id_of("NEW").await.unwrap();
    assert_eq!(column(&id, "stock").await, "0.00");
    let kind = db::query!("SELECT kind FROM gp247_shop_product WHERE id = {id}")
        .scalar::<i16>()
        .await
        .unwrap();
    assert_eq!(kind, Some(0), "kinds switched off make every product single");
    let delivery = db::query!("SELECT product_type FROM gp247_shop_product WHERE id = {id}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(
        delivery.as_deref(),
        Some("physical"),
        "the column default, as S-Cart PHP"
    );

    let page = app
        .get(format!("{PRODUCTS}/create"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("gates.fields.stock.enabled", false)
        .equals("gates.kinds", false);
}

/// A switch marked required refuses an empty value; decimal quantities follow the shop setting.
#[laravel::test(app = create)]
async fn required_switches_and_quantity_decimals_follow_the_configuration(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(form("REQ", &shirts), json!({ "price": "", "stock": "1.5" })))
        .await
        .assert_invalid(&["price", "stock"]);
    db::query!("UPDATE gp247_admin_config SET value = '1' WHERE key = 'product_qty_decimal' AND store_id = '0'")
        .update()
        .await
        .unwrap();
    laravel::resolve::<CoreConfigRepository>()
        .await
        .unwrap()
        .invalidate(&StoreId::global())
        .await
        .unwrap();
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(form("REQ", &shirts), json!({ "stock": "1.5" })))
        .await
        .assert_redirect();
}

/// With the price switched off, a promotion is held against the price the product has.
#[laravel::test(app = create)]
async fn a_promotion_is_compared_with_a_price_that_is_not_on_the_form(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(form("HIDDEN", &shirts))
        .await
        .assert_redirect();
    let id = id_of("HIDDEN").await.unwrap();
    switch_off(&["product_price"]).await;
    let promoted = |price: &str| {
        with(
            form("HIDDEN", &shirts),
            json!({ "promotion_use": "1", "promotion": { "price": price } }),
        )
    };
    app.post(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .json(promoted("150"))
        .await
        .assert_invalid(&["promotion.price"]);
    app.post(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .json(promoted("80"))
        .await
        .assert_redirect();
}

/// With promotions switched off, the price does not fall to or below a promotion that still sells; one that has ended does
/// not count.
#[laravel::test(app = create)]
async fn a_price_does_not_fall_below_a_promotion_that_is_not_on_the_form(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("UNSEEN", &shirts),
            json!({ "price": "100", "promotion_use": "1", "promotion": { "price": "80" } }),
        ))
        .await
        .assert_redirect();
    let id = id_of("UNSEEN").await.unwrap();
    switch_off(&["product_promotion"]).await;
    let priced = |price: &str| with(form("UNSEEN", &shirts), json!({ "price": price }));
    app.post(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .json(priced("50"))
        .await
        .assert_invalid(&["price"]);
    app.post(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .json(priced("90"))
        .await
        .assert_redirect();
    db::query!("UPDATE gp247_shop_product_promotion SET date_end = '2020-01-01' WHERE product_id = {id}")
        .update()
        .await
        .unwrap();
    app.post(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .json(priced("50"))
        .await
        .assert_redirect();
}
