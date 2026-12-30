//! Catalog fixtures of the shop-admin Feature-Tests: categories, brands, taxes and products inserted straight into
//! the test database (rolled back with each test), and a product form posted as JSON.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001

use laravel::db;
use serde_json::{Value, json};

/// Root store id.
pub const ROOT: &str = "1";

/// Inserts a category of `store` named `name` in every default language; returns its id.
pub async fn category(store: &str, alias: &str) -> String {
    let id = format!("CAT-{alias}");
    db::query!(
        "INSERT INTO gp247_shop_category (id, alias, status, sort, store_id) VALUES ({id}, {alias}, 1, 0, {store})"
    )
    .insert()
    .await
    .expect("insert category");
    for lang in ["en", "vi", "ja"] {
        let name = format!("{alias} {lang}");
        db::query!(
            "INSERT INTO gp247_shop_category_description (category_id, lang, name) VALUES ({id}, {lang}, {name})"
        )
        .insert()
        .await
        .expect("insert category text");
    }
    id
}

/// Inserts a brand of `store`; returns its id.
pub async fn brand(store: &str, alias: &str) -> String {
    let id = format!("BRA-{alias}");
    db::query!("INSERT INTO gp247_shop_brand (id, name, alias, store_id, status, sort) VALUES ({id}, {alias}, {alias}, {store}, 1, 0)")
        .insert()
        .await
        .expect("insert brand");
    id
}

/// Inserts a tax of `store` at `rate` percent; returns its id as text.
pub async fn tax(store: &str, name: &str, rate: &str) -> String {
    let rate: laravel::numeric::Decimal = rate.parse().expect("rate");
    db::query!("INSERT INTO gp247_shop_tax (name, value, store_id) VALUES ({name}, {rate}, {store}) RETURNING id::text")
        .scalar::<String>()
        .await
        .expect("insert tax")
        .expect("tax id")
}

/// Inserts an attribute group of `store`; returns its id as text.
pub async fn attribute_group(store: &str, name: &str) -> String {
    db::query!(
        "INSERT INTO gp247_shop_attribute_group (name, type, store_id) VALUES ({name}, 'radio', {store}) RETURNING id::text"
    )
    .scalar::<String>()
    .await
    .expect("insert group")
    .expect("group id")
}

/// Inserts a bare product of `store` of `kind` with `sku`; returns its id.
pub async fn product(store: &str, sku: &str, kind: i16) -> String {
    let id = format!("PRD-{sku}");
    let alias = sku.to_lowercase();
    db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, kind, status, store_id, stock) VALUES ({id}, {sku}, {alias}, {kind}, 1, {store}, 5)"
    )
    .insert()
    .await
    .expect("insert product");
    id
}

/// Texts of a product named `name` (suffixed by language) in every default language.
pub fn texts(name: &str) -> Value {
    json!({
        "en": { "name": name, "keyword": "", "description": "", "content": "" },
        "vi": { "name": format!("{name} VI") },
        "ja": { "name": format!("{name} JA") },
    })
}

/// A minimal single product form of `sku` in `category`.
pub fn form(sku: &str, category: &str) -> Value {
    json!({
        "kind": "0",
        "sku": sku,
        "descriptions": texts(&format!("Product {sku}")),
        "categories": [category],
        "price": "100",
        "stock": "10",
        "status": "1",
        "approve": "1",
        "sort": "0",
        "tax_id": "0",
    })
}

/// `base` with `extra` keys merged in.
pub fn with(mut base: Value, extra: Value) -> Value {
    if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            base.insert(key.clone(), value.clone());
        }
    }
    base
}

/// Id of the product with `sku` in the root store.
pub async fn id_of(sku: &str) -> Option<String> {
    db::query!("SELECT id FROM gp247_shop_product WHERE sku = {sku} AND store_id = '1'")
        .scalar::<String>()
        .await
        .expect("product id")
}
