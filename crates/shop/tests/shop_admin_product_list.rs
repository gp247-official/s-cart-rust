//! Feature-Test: the products list — an administrator finds products by sku, URL alias or name in the admin language
//! (wildcards typed are matched literally), narrows the list by category, and newest products come first.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-list-find
// @aidlc-story US-SADM-001
// @aidlc-adr ADR-shop-admin-catalog-interim-inputs

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, owner};
use support::catalog::{ROOT, category, form, with};

const PRODUCTS: &str = "/gp247_admin/product";

/// Skus listed for `query`, in order.
async fn listed(app: &Application, owner: &gp247_core::admin_shell::AdminUser, query: &str) -> Vec<String> {
    let page = app
        .get(format!("{PRODUCTS}?{query}"))
        .acting_as(owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::catalog/Products");
    page.page().props["rows"]["data"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| row["sku"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Sku, alias and name (in the admin language) all find a product; `%` and `_` are matched literally.
#[laravel::test(app = create)]
async fn an_administrator_finds_products_by_sku_alias_or_name(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let hats = category(ROOT, "hats").await;
    for (sku, alias, name, cat) in [
        ("TS-100", "linen-shirt", "Linen shirt", &shirts),
        ("HT-200", "straw-hat", "Straw hat", &hats),
        ("PCT-1", "fifty_percent", "Promo 50% off", &hats),
    ] {
        let mut body = with(form(sku, cat), json!({ "alias": alias }));
        body["descriptions"]["en"]["name"] = json!(name);
        app.post(PRODUCTS).acting_as(&owner).json(body).await.assert_redirect();
    }
    db::query!("UPDATE gp247_shop_product SET created_at = now() - interval '1 day' WHERE sku = 'TS-100'")
        .update()
        .await
        .unwrap();

    assert_eq!(listed(&app, &owner, "q=ts-1").await, ["TS-100"]);
    assert_eq!(listed(&app, &owner, "q=straw").await, ["HT-200"]);
    assert_eq!(
        listed(&app, &owner, "q=LINEN").await,
        ["TS-100"],
        "name in the admin language, any case"
    );
    assert_eq!(listed(&app, &owner, "q=50%25").await, ["PCT-1"]);
    assert!(
        listed(&app, &owner, "q=%25%25%25").await.is_empty(),
        "a typed % is not a wildcard"
    );
    assert_eq!(listed(&app, &owner, &format!("category={hats}")).await.len(), 2);
    assert_eq!(
        listed(&app, &owner, "").await.last().map(String::as_str),
        Some("TS-100"),
        "newest first"
    );
}
