//! Feature-Test: the product form — an administrator creates a single product with its texts, category, images,
//! variants, promotion and tags, opens and edits it, content may stay empty, the sku is unique in the store, and a
//! product that a combo lists cannot be deleted while other products delete with every part.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-product-content-optional
// @aidlc-story US-SADM-product-attribute-slug
// @aidlc-story US-SADM-product-tag-input
// @aidlc-story US-SADM-money-input-currency-hint
// @aidlc-adr ADR-shop-admin-catalog-service-layer
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::events::{ProductDeleted, ProductSaved, StockChanged};
use laravel::db;
use laravel::event;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, owner};
use support::catalog::{ROOT, attribute_group, category, form, id_of, product, with};

const PRODUCTS: &str = "/gp247_admin/product";

/// A count of rows matching a query about product `id`.
async fn count(sql_table: &str, column: &str, id: &str) -> i64 {
    let rows: Vec<i64> = match (sql_table, column) {
        ("gp247_shop_product_image", "product_id") => {
            db::query!("SELECT count(*) FROM gp247_shop_product_image WHERE product_id = {id}")
                .select_as()
                .await
        }
        ("gp247_shop_product_attribute", "product_id") => {
            db::query!("SELECT count(*) FROM gp247_shop_product_attribute WHERE product_id = {id}")
                .select_as()
                .await
        }
        ("gp247_shop_product_tag_pivot", "product_id") => {
            db::query!("SELECT count(*) FROM gp247_shop_product_tag_pivot WHERE product_id = {id}")
                .select_as()
                .await
        }
        ("gp247_shop_product_description", "product_id") => {
            db::query!("SELECT count(*) FROM gp247_shop_product_description WHERE product_id = {id}")
                .select_as()
                .await
        }
        ("gp247_shop_product_category", "product_id") => {
            db::query!("SELECT count(*) FROM gp247_shop_product_category WHERE product_id = {id}")
                .select_as()
                .await
        }
        ("gp247_shop_product_promotion", "product_id") => {
            db::query!("SELECT count(*) FROM gp247_shop_product_promotion WHERE product_id = {id}")
                .select_as()
                .await
        }
        _ => panic!("unknown count"),
    }
    .expect("count");
    rows[0]
}

/// A full single product is stored with every part and opens in the form.
#[laravel::test(app = create)]
async fn an_administrator_creates_a_single_product_with_all_its_parts(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let color = attribute_group(ROOT, "Color").await;
    db::query!(
        "INSERT INTO gp247_shop_product_tag (name, alias, status, sort, store_id) VALUES ('Sale', 'sale', 1, 0, '1')"
    )
    .insert()
    .await
    .unwrap();
    let events = event::fake();

    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("TS-01", &shirts),
            json!({
                "alias": "",
                "image": "/data/product/ts.png",
                "images": ["/data/product/ts-2.png", " "],
                "variants": [
                    { "attribute_group_id": color, "name": "Red", "add_price": "5", "slug": "dark_red", "sort": "1" },
                    { "attribute_group_id": "", "name": "dropped" },
                ],
                "promotion_use": "1",
                "promotion": { "price": "80", "date_start": "2026-12-01", "date_end": "2026-12-31T23:59" },
                "tags": "SALE, Summer Hit",
                "date_available": "2026-12-01",
            }),
        ))
        .await
        .assert_redirect();

    let id = id_of("TS-01").await.expect("product saved");
    assert!(id.starts_with("PRD-"), "{id}");
    let alias = db::query!("SELECT alias FROM gp247_shop_product WHERE id = {id}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(alias.as_deref(), Some("product-ts-01"), "alias from the first language");
    assert_eq!(count("gp247_shop_product_description", "product_id", &id).await, 3);
    assert_eq!(count("gp247_shop_product_category", "product_id", &id).await, 1);
    assert_eq!(count("gp247_shop_product_image", "product_id", &id).await, 1);
    assert_eq!(count("gp247_shop_product_attribute", "product_id", &id).await, 1);
    assert_eq!(count("gp247_shop_product_promotion", "product_id", &id).await, 1);
    assert_eq!(
        count("gp247_shop_product_tag_pivot", "product_id", &id).await,
        2,
        "existing Sale reused, Summer Hit created"
    );
    let slug = db::query!("SELECT slug FROM gp247_shop_product_attribute WHERE product_id = {id}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(slug.as_deref(), Some("dark-red"));
    events.assert_dispatched_where::<ProductSaved>(|saved| saved.id == id && saved.created);

    let page = app
        .get(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::catalog/ProductForm");
    page.equals("product.sku", "TS-01")
        .equals("product.descriptions.vi.name", "Product TS-01 VI")
        .equals("product.tags", "Sale, Summer Hit")
        .equals("product.dateAvailable", "2026-12-01")
        .equals("product.promotion.dateEnd", "2026-12-31T23:59")
        .equals("gates.fields.price.required", true);
}

/// Missing name, sku and category are refused field by field; the content may stay empty.
#[laravel::test(app = create)]
async fn missing_required_fields_are_refused_and_content_may_stay_empty(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(json!({ "kind": "0", "sku": " ", "descriptions": { "en": { "name": "Only en" } }, "price": "1" }))
        .await
        .assert_invalid(&["sku", "categories", "descriptions.vi.name"]);
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(form("EMPTY-CONTENT", &shirts))
        .await
        .assert_redirect();
    let id = id_of("EMPTY-CONTENT").await.unwrap();
    let content =
        db::query!("SELECT content FROM gp247_shop_product_description WHERE product_id = {id} AND lang = 'en'")
            .scalar::<String>()
            .await
            .unwrap();
    assert_eq!(content.as_deref(), Some(""));
}

/// A sku or alias another product of the store uses is refused; negative prices too (Q-C).
#[laravel::test(app = create)]
async fn a_used_sku_or_a_negative_price_is_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(form("DUP", &shirts))
        .await
        .assert_redirect();
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("DUP", &shirts),
            json!({ "alias": "product-dup", "price": "-1", "cost": "abc" }),
        ))
        .await
        .assert_invalid(&["price", "cost"]);
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(form("DUP", &shirts), json!({ "alias": "product-dup" })))
        .await
        .assert_invalid(&["sku", "alias"]);
}

/// Editing sets the stock to the typed number, tells listeners how it moved and keeps sold untouched.
#[laravel::test(app = create)]
async fn editing_sets_the_stock_and_reports_the_change(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(form("STK", &shirts))
        .await
        .assert_redirect();
    let id = id_of("STK").await.unwrap();
    db::query!("UPDATE gp247_shop_product SET sold = 4 WHERE id = {id}")
        .update()
        .await
        .unwrap();
    let events = event::fake();

    app.post(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .json(with(form("STK", &shirts), json!({ "stock": "3", "price": "120" })))
        .await
        .assert_redirect();

    let stock = db::query!(
        "SELECT stock::text || '/' || sold::text || '/' || price::text FROM gp247_shop_product WHERE id = {id}"
    )
    .scalar::<String>()
    .await
    .unwrap();
    assert_eq!(stock.as_deref(), Some("3.00/4.00/120.00"));
    events.assert_dispatched_where::<StockChanged>(|moved| {
        moved.product_id == id && moved.after == "3".parse::<laravel::numeric::Decimal>().unwrap()
    });
    app.post(format!("{PRODUCTS}/edit/PRD-UNKNOWN"))
        .acting_as(&owner)
        .json(form("X", &shirts))
        .await
        .assert_not_found();
}

/// Deleting a product removes its parts; a product listed by a combo stays and the combo is named (Q-D).
#[laravel::test(app = create)]
async fn a_product_inside_a_combo_cannot_be_deleted_and_others_delete_with_their_parts(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(form("GONE", &shirts))
        .await
        .assert_redirect();
    let gone = id_of("GONE").await.unwrap();
    let part = product(ROOT, "PART", 0).await;
    let combo = product(ROOT, "COMBO", 1).await;
    db::query!("INSERT INTO gp247_shop_product_build (build_id, product_id, quantity) VALUES ({combo}, {part}, 1)")
        .insert()
        .await
        .unwrap();
    let events = event::fake();

    app.post(format!("{PRODUCTS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [part.clone(), gone.clone()] }))
        .await
        .assert_invalid(&["ids"]);
    assert!(
        id_of("PART").await.is_some() && id_of("GONE").await.is_some(),
        "nothing deleted"
    );

    app.post(format!("{PRODUCTS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [gone.clone()] }))
        .await
        .assert_redirect();
    assert!(id_of("GONE").await.is_none());
    assert_eq!(count("gp247_shop_product_description", "product_id", &gone).await, 0);
    assert_eq!(count("gp247_shop_product_category", "product_id", &gone).await, 0);
    events.assert_dispatched_where::<ProductDeleted>(|deleted| deleted.sku == "GONE");

    app.post(format!("{PRODUCTS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [part, combo] }))
        .await
        .assert_redirect();
    assert!(
        id_of("PART").await.is_none() && id_of("COMBO").await.is_none(),
        "a combo deleted with its part"
    );
}

/// Text of `key` in the admin dictionary the page `path` announces (keys hold dots, so JSON paths cannot reach them).
async fn dictionary_label(
    app: &Application,
    admin: &gp247_core::admin_shell::infrastructure::models::AdminUser,
    path: &str,
    key: &str,
) -> Option<String> {
    let page = app.get(path).acting_as(admin).await.assert_ok().assert_inertia();
    let url = page.page().props["i18n"]["url"]
        .as_str()
        .expect("dictionary url")
        .to_string();
    let dictionary = app.get(url.as_str()).acting_as(admin).await;
    dictionary
        .json()
        .get(key)
        .and_then(|text| text.as_str())
        .map(str::to_string)
}

/// The product form's labels (S-Cart `product.*` keys) reach the admin screen instead of showing as raw keys.
#[laravel::test(app = create)]
async fn the_product_form_labels_reach_the_admin_screen(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let path = format!("{PRODUCTS}/create");
    assert_eq!(
        dictionary_label(&app, &owner, &path, "product.name").await.as_deref(),
        Some("Name")
    );
}

/// A promotion sells for less than the price and for more than nothing; the form names the field and stores nothing else.
#[laravel::test(app = create)]
async fn a_promotion_for_nothing_or_above_the_price_is_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let on_sale = |price: &str| {
        with(
            form("PROMO", &shirts),
            json!({ "price": "100", "promotion_use": "1", "promotion": { "price": price } }),
        )
    };
    for wrong in ["0", "100", "150"] {
        app.post(PRODUCTS)
            .acting_as(&owner)
            .json(on_sale(wrong))
            .await
            .assert_invalid(&["promotion.price"]);
    }
    assert!(id_of("PROMO").await.is_none());
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(on_sale("99.99"))
        .await
        .assert_redirect();
    let id = id_of("PROMO").await.unwrap();
    app.post(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .json(with(on_sale("99.99"), json!({ "price": "90" })))
        .await
        .assert_invalid(&["promotion.price"]);
}
