//! Feature-Test: the shipping panel of an order — staff see the prefilled form, book, sync, print the label and cancel
//! through the admin screen; another store's order is not found, a closed order is view-only, and an administrator
//! without the order permission is stopped by the admin fence.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-shipment-lifecycle
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_shipping::application::shipments::active;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{admin, assert_shop_page, owner};
use support::shipping::{CORE_SHIP, order, shipments_create, shipping_on};

fn panel(id: &str) -> String {
    format!("/gp247_admin/order/shipment/{id}")
}

#[laravel::test(app = shipments_create)]
async fn staff_book_sync_print_and_cancel_from_the_panel(app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let id = order("ORD-PNL1", "CashPayment", "300000", 1).await;
    let owner = owner().await;
    let page = app.get(panel(&id)).acting_as(&owner).await.assert_ok().assert_inertia();
    assert_shop_page(&page, "shop::shipping/OrderShipment");
    let props = &page.page().props;
    assert_eq!(props["defaults"]["plugin_key"], CORE_SHIP);
    let cod: laravel::numeric::Decimal = props["defaults"]["cod_amount"]
        .as_str()
        .expect("amount")
        .parse()
        .expect("decimal");
    assert_eq!(
        cod,
        laravel::numeric::Decimal::from(300_000),
        "cash on delivery collects the balance"
    );
    let carrier = props["carriers"]
        .as_array()
        .expect("carriers")
        .iter()
        .find(|c| c["id"] == CORE_SHIP)
        .expect("carrier");
    assert_eq!(carrier["fields"][0]["name"], "pick_shift");

    app.post(format!("{}/create", panel(&id)))
        .acting_as(&owner)
        .json(json!({
            "plugin_key": CORE_SHIP, "service_code": "road", "name": "Nguyễn Văn B", "phone": "0912345678",
            "province": "Hà Nội", "ward": "Ba Đình", "address": "1 Hoàng Diệu", "weight_grams": 1200,
            "declared_value": "300000", "cod_amount": "300000", "extra": { "pick_shift": "morning", "unknown": "x" }
        }))
        .await
        .assert_redirect();
    let shipment = active(&id).await.expect("active").expect("booked");
    assert_eq!(shipment.cod_amount, laravel::numeric::Decimal::from(300_000));
    let sid = shipment.id.as_str();
    let stored: Option<String> = db::query!("SELECT request FROM gp247_shop_shipment WHERE id = {sid}")
        .scalar()
        .await
        .expect("request");
    let request: serde_json::Value = serde_json::from_str(&stored.expect("stored request")).expect("json");
    assert_eq!(
        request["extra"],
        json!({ "pick_shift": "morning" }),
        "only the carrier's own fields are sent"
    );

    app.post(format!("{}/sync", panel(&id)))
        .acting_as(&owner)
        .json(json!({ "shipment": shipment.id }))
        .await
        .assert_redirect();
    app.get(format!("{}/document/label?shipment={}", panel(&id), shipment.id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_header("content-type", "application/pdf");
    app.get(format!("{}/document/receipt?shipment={}", panel(&id), shipment.id))
        .acting_as(&owner)
        .await
        .assert_not_found();
    app.post(format!("{}/cancel", panel(&id)))
        .acting_as(&owner)
        .json(json!({ "shipment": shipment.id }))
        .await
        .assert_redirect();
    assert!(active(&id).await.expect("active").is_none());
}

#[laravel::test(app = shipments_create)]
async fn a_closed_order_is_view_only_and_a_refusal_is_explained(app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let id = order("ORD-PNL2", "BankTransfer", "0", 5).await;
    let owner = owner().await;
    let page = app.get(panel(&id)).acting_as(&owner).await.assert_ok().assert_inertia();
    assert_eq!(page.page().props["order"]["locked"], true);
    app.post(format!("{}/create", panel(&id)))
        .acting_as(&owner)
        .json(json!({
            "plugin_key": CORE_SHIP, "name": "B", "phone": "1", "province": "HN", "address": "x", "weight_grams": 10,
            "declared_value": "0", "cod_amount": "0"
        }))
        .await
        .assert_invalid(&["plugin_key"]);
}

#[laravel::test(app = shipments_create)]
async fn unknown_orders_and_staff_without_permission_get_nothing(app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let owner = owner().await;
    app.get(panel("ORD-NONE")).acting_as(&owner).await.assert_not_found();
    let id = order("ORD-PNL3", "BankTransfer", "0", 1).await;
    let clerk = admin("clerk", None).await;
    let refused = app.get(panel(&id)).acting_as(&clerk).await;
    assert!(
        matches!(refused.status().as_u16(), 403 | 302),
        "fenced: {}",
        refused.status()
    );
}

#[laravel::test(app = shipments_create)]
async fn a_booking_sent_like_the_browser_with_empty_optional_boxes_is_accepted(app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let id = order("ORD-PNL9", "BankTransfer", "300000", 1).await;
    let owner = owner().await;
    app.post(format!("{}/create", panel(&id)))
        .acting_as(&owner)
        .json(json!({
            "plugin_key": CORE_SHIP, "service_code": "", "name": "Nguyễn Văn B", "phone": "0912345678",
            "province": "Hà Nội", "district": "", "ward": "", "address": "1 Hoàng Diệu", "address2": "",
            "weight_grams": 1200, "length_cm": 0, "width_cm": 0, "height_cm": 0,
            "declared_value": "300000", "cod_amount": "0", "note": "", "extra": { "pick_shift": "" }
        }))
        .await
        .assert_redirect();
    assert!(active(&id).await.expect("active").is_some(), "booked");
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

/// The address labels of the booking form (S-Cart `customer.*` keys) reach the panel instead of showing as raw keys.
#[laravel::test(app = shipments_create)]
async fn the_booking_form_address_labels_reach_the_panel(app: Application) {
    assert_test_database().await;
    let id = order("ORD-PNL8", "BankTransfer", "300000", 1).await;
    let owner = owner().await;
    assert_eq!(
        dictionary_label(&app, &owner, &panel(&id), "customer.city")
            .await
            .as_deref(),
        Some("City / Province")
    );
}
