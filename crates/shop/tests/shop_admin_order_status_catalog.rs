//! Feature-Test: the invoice prints an order of the administrator's stores with the shipping panel data on the detail,
//! and the status lists rename and add statuses while the ids the shop relies on, or a status an order still uses,
//! cannot be deleted.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-SADM-payment-status-enum-alignment
// @aidlc-adr ADR-shop-admin-order-screen-composition
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards

mod support;

use gp247_core::testing::lost_connection::lose_connection_on_insert;
use gp247_core::testing::{ConcurrentDatabase, assert_test_database, guarded_concurrent_application};
use gp247_shop::shop_admin::application::order::queries::{StatusTable, statuses};
use gp247_shop::shop_admin::application::order::status_catalog::add;
use gp247_shop::shop_admin::domain::order::status::NEW;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, owner};
use support::order::{ROOT, order, product};

#[laravel::test(app = create)]
async fn the_invoice_prints_an_order_and_the_detail_carries_the_shipping_panel(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirt = product(ROOT, "INV", "5").await;
    let id = order(ROOT, "OD-INV", NEW, &[(&shirt, "1", "10")]).await;

    let page = app
        .get(format!("/gp247_admin/order/invoice?order_id={id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::order/OrderInvoice");
    assert_eq!(page.page().props["detail"]["order"]["id"], id);
    app.get("/gp247_admin/order/invoice?order_id=OD-NONE")
        .acting_as(&owner)
        .await
        .assert_not_found();

    let detail = app
        .get(format!("/gp247_admin/order/detail/{id}"))
        .acting_as(&owner)
        .await
        .assert_inertia();
    assert_eq!(detail.page().props["shipment"]["order"]["id"], id);
}

#[laravel::test(app = create)]
async fn statuses_are_renamed_and_added_but_business_or_used_ones_are_never_deleted(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirt = product(ROOT, "STAT", "5").await;

    let page = app
        .get("/gp247_admin/order_status")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::order/OrderStatuses");
    app.post("/gp247_admin/order_status")
        .acting_as(&owner)
        .json(json!({ "id": 1, "name": "Fresh" }))
        .await
        .assert_redirect();
    app.post("/gp247_admin/order_status")
        .acting_as(&owner)
        .json(json!({ "name": "Packed" }))
        .await
        .assert_redirect();
    let rows = statuses(StatusTable::Order).await.unwrap();
    assert_eq!(rows[0], (1, "Fresh".to_string()));
    let packed = rows.iter().find(|(_, n)| n == "Packed").unwrap().0;
    assert!(packed >= 8, "added ids come after the business ids");

    app.post("/gp247_admin/order_status")
        .acting_as(&owner)
        .json(json!({ "id": 4, "delete": true }))
        .await
        .assert_invalid(&["id"]);
    order(ROOT, "OD-STAT", packed, &[(&shirt, "1", "10")]).await;
    app.post("/gp247_admin/order_status")
        .acting_as(&owner)
        .json(json!({ "id": packed, "delete": true }))
        .await
        .assert_invalid(&["id"]);
    app.post("/gp247_admin/shipping_status")
        .acting_as(&owner)
        .json(json!({ "name": "Lost" }))
        .await
        .assert_redirect();
    let lost = statuses(StatusTable::Shipping)
        .await
        .unwrap()
        .into_iter()
        .find(|(_, n)| n == "Lost")
        .unwrap()
        .0;
    app.post("/gp247_admin/shipping_status")
        .acting_as(&owner)
        .json(json!({ "id": lost, "delete": true }))
        .await
        .assert_redirect();
    app.post("/gp247_admin/payment_status")
        .acting_as(&owner)
        .json(json!({ "id": 2, "name": " " }))
        .await
        .assert_invalid(&["name"]);
    app.get("/gp247_admin/payment_status")
        .acting_as(&owner)
        .await
        .assert_ok();
}

#[laravel::test(app = create)]
async fn every_status_list_renames_adds_and_deletes_its_own_statuses() {
    assert_test_database().await;
    support::order::statuses().await;
    use gp247_shop::shop_admin::application::order::status_catalog::{CatalogRefusal, add, delete, rename};
    for table in [StatusTable::Order, StatusTable::Payment, StatusTable::Shipping] {
        assert_eq!(rename(table, 1, "Renamed").await.unwrap(), Ok(()));
        assert_eq!(
            rename(table, 999, "Nobody").await.unwrap(),
            Err(CatalogRefusal::Unknown)
        );
        let id = add(table, "Extra").await.unwrap().unwrap();
        assert_eq!(delete(table, id).await.unwrap(), Ok(()));
        assert_eq!(delete(table, id).await.unwrap(), Err(CatalogRefusal::Unknown));
        assert_eq!(delete(table, 1).await.unwrap(), Err(CatalogRefusal::Business));
        assert_eq!(add(table, "").await.unwrap(), Err(CatalogRefusal::Name));
        assert_eq!(statuses(table).await.unwrap()[0].1, "Renamed");
    }
}

/// The shop on the database for tests that need real commits.
fn create_concurrent() -> Application {
    guarded_concurrent_application(support::storefront::builder(), env!("CARGO_MANIFEST_DIR")).create()
}

/// A status whose write loses the database connection is refused in each of the three lists, not added twice.
#[laravel::test(app = create_concurrent)]
async fn a_status_is_not_added_twice_when_the_database_connection_is_lost(app: Application) {
    const NAME: &str = "Cut off";
    let _turn = ConcurrentDatabase::ready(&app).await;
    let take = async || {
        db::query!(
            "WITH o AS (DELETE FROM gp247_shop_order_status WHERE name = {NAME} RETURNING 1),
                  p AS (DELETE FROM gp247_shop_payment_status WHERE name = {NAME} RETURNING 1),
                  s AS (DELETE FROM gp247_shop_shipping_status WHERE name = {NAME} RETURNING 1)
             SELECT (SELECT COUNT(*) FROM o) + (SELECT COUNT(*) FROM p) + (SELECT COUNT(*) FROM s)"
        )
        .scalar::<i64>()
        .await
        .expect("remove the statuses of the run")
        .unwrap_or_default()
    };
    take().await;
    for (list, table) in [
        (StatusTable::Order, "gp247_shop_order_status"),
        (StatusTable::Payment, "gp247_shop_payment_status"),
        (StatusTable::Shipping, "gp247_shop_shipping_status"),
    ] {
        let lost = lose_connection_on_insert(table, async || add(list, NAME).await).await;
        let rows = take().await;
        assert!(lost.answer.is_err(), "{table}: {lost:?}");
        assert_eq!((lost.attempts, rows), (1, 0), "{table}");
    }
}
