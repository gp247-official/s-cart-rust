//! Feature-Test: custom fields on the shop's records — the product form shows the fields switched on, checks their
//! values by kind and saves them; a switched-off field keeps its value; a duplicated product takes every value; and
//! deleting a product, brand, category or supplier leaves no value behind.
// @aidlc-unit shop-admin
// @aidlc-story US-CMP-custom-field-hardening
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-story US-SADM-product-duplicate
// @aidlc-adr ADR-shop-admin-custom-field-seam

mod support;

use gp247_core::admin_shell::application::registry::AdminRegistry;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::product::duplicate::duplicate;
use gp247_shop::shop_admin::application::{brand, category as categories, supplier};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{create, owner};
use support::catalog::{ROOT, category, form, id_of, with};

const PRODUCTS: &str = "/gp247_admin/product";
const PRODUCT_ENTITY: &str = "gp247_shop_product";

/// Inserts a definition of `entity` and returns its id.
async fn define(entity: &str, code: &str, option: &str, choices: &str, required: bool) -> String {
    let id = format!("CF-{entity}-{code}");
    let required = i32::from(required);
    db::query!(
        "INSERT INTO gp247_admin_custom_field (id, type, code, name, required, status, option, \"default\")
         VALUES ({id}, {entity}, {code}, {code}, {required}, 1, {option}, {choices})"
    )
    .insert()
    .await
    .expect("insert definition");
    id
}

/// Stored value of definition `field` for record `rel`.
async fn value(field: &str, rel: &str) -> Option<String> {
    db::query!("SELECT text FROM gp247_admin_custom_field_detail WHERE custom_field_id = {field} AND rel_id = {rel}")
        .scalar::<String>()
        .await
        .expect("read value")
}

/// Stores a value directly (a value left by an import).
async fn put(field: &str, rel: &str, text: &str) {
    let id = laravel::str::uuid7().to_string();
    db::query!(
        "INSERT INTO gp247_admin_custom_field_detail (id, custom_field_id, rel_id, text) VALUES ({id}, {field}, {rel}, {text})"
    )
    .insert()
    .await
    .expect("insert value");
}

/// The product form lists the fields switched on, refuses values of the wrong kind and saves the good ones.
#[laravel::test(app = create)]
async fn the_product_form_shows_checks_and_saves_custom_fields(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let origin = define(PRODUCT_ENTITY, "origin", "text", "", true).await;
    let site = define(PRODUCT_ENTITY, "site", "url", "", false).await;
    let sizes = define(
        PRODUCT_ENTITY,
        "sizes",
        "checkbox",
        r#"{"s":"Small","m":"Medium","l":"Large"}"#,
        false,
    )
    .await;

    let page = app
        .get(format!("{PRODUCTS}/create"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.has_count("customFields", 3)
        .equals("customFields.0.code", "origin")
        .equals("customFields.0.required", true)
        .has_count("customFields.2.choices", 3);

    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("CF-1", &shirts),
            json!({ "custom_fields": { "origin": "", "site": "javascript:alert(1)" }, "custom_field_lists": { "sizes": ["xl"] } }),
        ))
        .await
        .assert_invalid(&["custom_fields.origin", "custom_fields.site", "custom_fields.sizes"]);
    assert!(
        id_of("CF-1").await.is_none(),
        "nothing is saved when a custom field is wrong"
    );

    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("CF-1", &shirts),
            json!({
                "custom_fields": { "origin": "Made in <Vietnam>", "site": "https://example.test/cf-1" },
                "custom_field_lists": { "sizes": ["m", "s"] },
            }),
        ))
        .await
        .assert_redirect();
    let id = id_of("CF-1").await.expect("product saved");
    assert_eq!(
        value(&origin, &id).await.as_deref(),
        Some("Made in <Vietnam>"),
        "stored as typed"
    );
    assert_eq!(value(&site, &id).await.as_deref(), Some("https://example.test/cf-1"));
    assert_eq!(
        value(&sizes, &id).await.as_deref(),
        Some("s,m"),
        "ticked values in choice order"
    );

    let edit = app
        .get(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    edit.equals("customFields.0.value", "Made in <Vietnam>")
        .equals("customFields.2.value", "s,m");
}

/// A field switched off keeps the value it had, and a duplicated product takes every value of its source.
#[laravel::test(app = create)]
async fn a_switched_off_field_keeps_its_value_and_a_copy_takes_every_value(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let origin = define(PRODUCT_ENTITY, "origin", "text", "", false).await;
    let care = define(PRODUCT_ENTITY, "care", "text", "", false).await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("CF-2", &shirts),
            json!({ "custom_fields": { "origin": "Hue", "care": "Hand wash" } }),
        ))
        .await
        .assert_redirect();
    let id = id_of("CF-2").await.expect("product saved");

    db::query!("UPDATE gp247_admin_custom_field SET status = 0 WHERE id = {origin}")
        .update()
        .await
        .expect("switch off");
    app.post(format!("{PRODUCTS}/edit/{id}"))
        .acting_as(&owner)
        .json(with(
            form("CF-2", &shirts),
            json!({ "custom_fields": { "care": "Machine wash" } }),
        ))
        .await
        .assert_redirect();
    assert_eq!(
        value(&origin, &id).await.as_deref(),
        Some("Hue"),
        "the switched-off field keeps its value"
    );
    assert_eq!(value(&care, &id).await.as_deref(), Some("Machine wash"));

    let context = WriteContext::admin(StoreId::root(), "AU-owner", true);
    let copy = duplicate(&context, &id).await.expect("duplicate").expect("copied");
    assert_eq!(value(&origin, &copy).await.as_deref(), Some("Hue"));
    assert_eq!(value(&care, &copy).await.as_deref(), Some("Machine wash"));
}

/// Deleting a product, a brand, a category or a supplier removes the custom field values they held.
#[laravel::test(app = create)]
async fn deleting_a_record_removes_its_custom_field_values(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let hats = category(ROOT, "hats").await;
    let note = define(PRODUCT_ENTITY, "note", "text", "", false).await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("CF-3", &shirts),
            json!({ "custom_fields": { "note": "fragile" } }),
        ))
        .await
        .assert_redirect();
    let product = id_of("CF-3").await.expect("product saved");
    app.post(format!("{PRODUCTS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [product] }))
        .await
        .assert_redirect();
    assert_eq!(value(&note, &product).await, None);

    let brand_id = support::catalog::brand(ROOT, "acme").await;
    let supplier_id: String = {
        let id = laravel::str::uuid7().to_string();
        db::query!("INSERT INTO gp247_shop_supplier (id, name, alias, store_id) VALUES ({id}, 'Mill', 'mill', '1')")
            .insert()
            .await
            .expect("insert supplier");
        id
    };
    let on_brand = define("gp247_shop_brand", "tier", "text", "", false).await;
    let on_category = define("gp247_shop_category", "season", "text", "", false).await;
    let on_supplier = define("gp247_shop_supplier", "region", "text", "", false).await;
    put(&on_brand, &brand_id, "gold").await;
    put(&on_category, &hats, "summer").await;
    put(&on_supplier, &supplier_id, "north").await;

    brand::delete(std::slice::from_ref(&brand_id), &None)
        .await
        .expect("delete brand");
    categories::delete(std::slice::from_ref(&hats), &None)
        .await
        .expect("delete category");
    supplier::delete(std::slice::from_ref(&supplier_id), &None)
        .await
        .expect("delete supplier");
    assert_eq!(value(&on_brand, &brand_id).await, None);
    assert_eq!(value(&on_category, &hats).await, None);
    assert_eq!(value(&on_supplier, &supplier_id).await, None);
}

/// The shop offers products and customers to the custom field screen, and registers the customers' password policy.
#[laravel::test(app = create)]
async fn the_shop_registers_its_custom_field_entities_and_the_customer_password_policy(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let page = app
        .get("/gp247_admin/custom_field")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("entities.0.value", "gp247_shop_customer")
        .equals("entities.1.value", "gp247_shop_product");
    let registry = laravel::resolve::<AdminRegistry>().await.expect("registry");
    let audience = registry.password_audience("customer").expect("customer audience");
    assert_eq!((audience.defaults.min(), audience.defaults.max()), (8, 64));
}
