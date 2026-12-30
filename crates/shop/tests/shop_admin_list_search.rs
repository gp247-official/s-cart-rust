//! Feature-Test: the search box of the shop's admin lists — a keyword keeps the records that contain it in any searchable
//! column and drops the others; a keyword nothing contains leaves the list empty.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-004
// @aidlc-story US-SADM-005
// @aidlc-story US-SADM-product-tag-manager

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::admin::{create, owner};

/// Adds a record through the screen at `path`.
async fn add(app: &Application, owner: &AdminUser, path: &str, body: Value) {
    app.post(path).acting_as(owner).json(body).await.assert_redirect();
}

/// Number of records the list at `path` shows for `keyword`.
async fn found(app: &Application, owner: &AdminUser, path: &str, keyword: &str) -> u64 {
    let page = app
        .get(format!("{path}?q={keyword}"))
        .acting_as(owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.page().props["rows"]["total"]
        .as_u64()
        .unwrap_or_else(|| panic!("{path}: rows.total"))
}

/// Asserts what the list at `path` shows for each `(keyword, count)`.
async fn assert_found(app: &Application, owner: &AdminUser, path: &str, expected: &[(&str, u64)]) {
    for (keyword, count) in expected {
        assert_eq!(found(app, owner, path, keyword).await, *count, "{path}?q={keyword}");
    }
}

/// Catalog lists: attribute groups, brands, suppliers and product tags.
#[laravel::test(app = create)]
async fn the_catalog_lists_find_records_by_their_searchable_columns(app: Application) {
    assert_test_database().await;
    let owner = owner().await;

    let groups = "/gp247_admin/attribute_group";
    add(&app, &owner, groups, json!({ "name": "Zq Colour" })).await;
    add(&app, &owner, groups, json!({ "name": "Zq Width" })).await;
    assert_found(
        &app,
        &owner,
        groups,
        &[("colour", 1), ("zq", 2), ("nothing-like-it", 0)],
    )
    .await;

    let brands = "/gp247_admin/brand";
    for name in ["Zq Acme", "Zq Globex"] {
        add(
            &app,
            &owner,
            brands,
            json!({ "name": name, "image": "/b.png", "sort": "0", "status": "1" }),
        )
        .await;
    }
    assert_found(
        &app,
        &owner,
        brands,
        &[("globex", 1), ("zq-acme", 1), ("nothing-like-it", 0)],
    )
    .await;

    let suppliers = "/gp247_admin/supplier";
    add(
        &app,
        &owner,
        suppliers,
        json!({ "name": "Zq North", "image": "/s.png", "email": "north@zq.example", "phone": "0901111", "sort": "0" }),
    )
    .await;
    add(
        &app,
        &owner,
        suppliers,
        json!({ "name": "Zq South", "image": "/s.png", "email": "south@zq.example", "phone": "0902222", "sort": "0" }),
    )
    .await;
    assert_found(
        &app,
        &owner,
        suppliers,
        &[
            ("north", 1),
            ("south@zq", 1),
            ("0902222", 1),
            ("zq", 2),
            ("nothing-like-it", 0),
        ],
    )
    .await;

    let tags = "/gp247_admin/product_tag";
    for name in ["Zq Winter", "Zq Summer"] {
        add(&app, &owner, tags, json!({ "name": name, "sort": "0", "status": "1" })).await;
    }
    assert_found(
        &app,
        &owner,
        tags,
        &[("winter", 1), ("zq-summer", 1), ("nothing-like-it", 0)],
    )
    .await;
}

/// Customer lists: customers and subscribers.
#[laravel::test(app = create)]
async fn the_customer_lists_find_records_by_their_searchable_columns(app: Application) {
    assert_test_database().await;
    let owner = owner().await;

    let customers = "/gp247_admin/customer";
    add(
        &app,
        &owner,
        customers,
        json!({
            "first_name": "Zqminh", "email": "minh@zq.example", "phone": "0912345678", "status": "1",
            "address": { "address1": "1 Le Loi" },
        }),
    )
    .await;
    add(
        &app,
        &owner,
        customers,
        json!({
            "first_name": "Zqlan", "email": "lan@zq.example", "phone": "0987654321", "status": "1",
            "address": { "address1": "2 Le Loi" },
        }),
    )
    .await;
    // WHY not through the form: the shop hides the last name until a setting shows it, and drops what is sent for it.
    db::query!("UPDATE gp247_shop_customer SET last_name = 'Nguyen' WHERE email = 'lan@zq.example'")
        .update()
        .await
        .expect("set the last name");
    assert_found(
        &app,
        &owner,
        customers,
        &[
            ("zqminh", 1),
            ("lan@zq", 1),
            ("nguyen", 1),
            ("zq.example", 2),
            ("nothing-like-it", 0),
        ],
    )
    .await;

    let subscribers = "/gp247_admin/subscribe";
    for email in ["one@zq.example", "two@zq.example"] {
        add(&app, &owner, subscribers, json!({ "email": email, "status": "1" })).await;
    }
    assert_found(
        &app,
        &owner,
        subscribers,
        &[("one@", 1), ("zq.example", 2), ("nothing-like-it", 0)],
    )
    .await;
}

/// Setting lists: currencies and taxes.
#[laravel::test(app = create)]
async fn the_setting_lists_find_records_by_their_searchable_columns(app: Application) {
    assert_test_database().await;
    let owner = owner().await;

    let currencies = "/gp247_admin/currency";
    for (name, code) in [("Zq Yen", "JPY"), ("Zq Baht", "THB")] {
        add(
            &app,
            &owner,
            currencies,
            json!({
                "name": name, "code": code, "symbol": "Y", "exchange_rate": "2", "precision": "2",
                "symbol_first": "0", "thousands": ",", "sort": "0", "status": "1",
            }),
        )
        .await;
    }
    assert_found(
        &app,
        &owner,
        currencies,
        &[("yen", 1), ("thb", 1), ("zq", 2), ("nothing-like-it", 0)],
    )
    .await;

    let taxes = "/gp247_admin/tax";
    for name in ["Zq Sales", "Zq Import"] {
        add(&app, &owner, taxes, json!({ "name": name, "value": "8" })).await;
    }
    assert_found(&app, &owner, taxes, &[("import", 1), ("zq", 2), ("nothing-like-it", 0)]).await;
}
