//! Feature-Test: the Suppliers screen — an administrator adds and edits suppliers with contact details, their id and
//! alias follow S-Cart, bad contact details are refused, and a deleted supplier leaves its products in place.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, owner};

const SUPPLIERS: &str = "/gp247_admin/supplier";

/// Supplier row as stored.
#[derive(Debug, db::FromRow)]
struct Stored {
    id: String,
    alias: String,
    email: Option<String>,
    phone: Option<String>,
    store_id: String,
}

/// The supplier named `name`.
async fn stored(name: &str) -> Option<Stored> {
    db::query!("SELECT id, alias, email, phone, store_id FROM gp247_shop_supplier WHERE name = {name}")
        .select_as::<Stored>()
        .await
        .expect("select supplier")
        .into_iter()
        .next()
}

/// A new supplier gets an `SUP-` id, an alias from its name and the store of the administrator.
#[laravel::test(app = create)]
async fn an_administrator_adds_a_supplier_with_contact_details(app: Application) {
    assert_test_database().await;
    let owner = owner().await;

    app.post(SUPPLIERS)
        .acting_as(&owner)
        .json(json!({ "name": "Nhà Phân Phối Á", "image": "/data/sup.png", "email": "sales@npp.example", "phone": "0909", "sort": "1" }))
        .await
        .assert_redirect();

    let supplier = stored("Nhà Phân Phối Á").await.expect("saved");
    assert!(supplier.id.starts_with("SUP-"), "{}", supplier.id);
    assert_eq!(supplier.alias, "nha-phan-phoi-a");
    assert_eq!(supplier.email.as_deref(), Some("sales@npp.example"));
    assert_eq!(
        (supplier.phone.as_deref(), supplier.store_id.as_str()),
        (Some("0909"), "1")
    );

    let page = app
        .get(format!("{SUPPLIERS}?edit={}", supplier.id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::catalog/Suppliers");
    page.equals("editing.email", "sales@npp.example");
}

/// An email that is not an address, a phone longer than the column and a missing image are refused.
#[laravel::test(app = create)]
async fn bad_contact_details_are_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(SUPPLIERS)
        .acting_as(&owner)
        .json(json!({ "name": "X", "email": "not-an-email", "phone": "0123456789012345678901", "sort": "0" }))
        .await
        .assert_invalid(&["email", "phone", "image"]);
    assert!(stored("X").await.is_none());
}

/// Editing saves the new values; deleting keeps the products' reference, as in S-Cart PHP.
#[laravel::test(app = create)]
async fn an_administrator_edits_then_deletes_a_supplier(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(SUPPLIERS)
        .acting_as(&owner)
        .json(json!({ "name": "First", "image": "/a.png", "sort": "0" }))
        .await;
    let id = stored("First").await.unwrap().id;
    app.post(format!("{SUPPLIERS}/{id}"))
        .acting_as(&owner)
        .json(json!({ "name": "Second", "image": "/a.png", "phone": "123", "sort": "0" }))
        .await
        .assert_redirect();
    assert_eq!(stored("Second").await.unwrap().phone.as_deref(), Some("123"));

    db::query!("INSERT INTO gp247_shop_product (id, sku, alias, supplier_id) VALUES ('PRD-S', 'PS', 'ps', {id})")
        .insert()
        .await
        .unwrap();
    app.post(format!("{SUPPLIERS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [id.clone()] }))
        .await
        .assert_redirect();
    assert!(stored("Second").await.is_none());
    let kept = db::query!("SELECT supplier_id FROM gp247_shop_product WHERE id = 'PRD-S'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(kept, Some(id));
}
