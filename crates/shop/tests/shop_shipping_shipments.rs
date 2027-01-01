//! Feature-Test: staff book, cancel and print shipments of an order with the carrier — the booking keeps the tracking
//! number and a history line, a cancelled order cannot ship, a second booking waits for the first to be cancelled and
//! then uses a new reference, a carrier refusing to cancel keeps the shipment, labels come through the shop, and a
//! hand-written tracking number blocks booking.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-shipment-lifecycle
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shipping::DocumentType;
use std::time::Duration;

use gp247_shop::shop_shipping::application::shipments::{
    BookingInput, ShipmentError, active, cancel, create, defaults, document, order, record_manual, timeline,
};
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use support::shipping::{CORE_SHIP, FLAT, history, order as new_order, set_config, shipments_create, shipping_on};

/// The prefilled form of `id`.
async fn form(id: &str) -> BookingInput {
    let facts = order(id, None).await.expect("order").expect("exists");
    defaults(&facts, "vi").await.expect("defaults")
}

#[laravel::test(app = shipments_create)]
async fn booking_keeps_the_tracking_number_and_writes_history(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let id = new_order("ORD-SHIP1", "BankTransfer", "300000", 1).await;
    let input = form(&id).await;
    assert_eq!(input.plugin_key, CORE_SHIP, "the carrier of the order is preselected");
    assert_eq!(
        (input.name.as_str(), input.province.as_str()),
        ("Nguyễn Văn B", "Hà Nội")
    );
    assert_eq!(
        input.weight_grams, 1000,
        "two lines of a removed product at the default 500 g"
    );
    assert_eq!(input.cod_amount, Decimal::from(0), "not a cash-on-delivery order");

    let facts = order(&id, None).await.expect("order").expect("exists");
    let shipment = create(&facts, &input, "ADM1", "vi").await.expect("booked");
    assert_eq!(shipment.tracking_number, "T-ORD-SHIP1");
    assert_eq!(shipment.status, "pending");
    assert_eq!(shipment.tracking_url, "https://track.example.test/T");
    assert_eq!(timeline(&shipment.id).await.expect("timeline").len(), 1);
    let lines = history(&id).await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("T-ORD-SHIP1"), "{lines:?}");
}

#[laravel::test(app = shipments_create)]
async fn a_closed_order_or_a_carrier_that_cannot_book_does_not_ship(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let closed = new_order("ORD-SHIP2", "BankTransfer", "0", 5).await;
    let facts = order(&closed, None).await.expect("order").expect("exists");
    let input = form(&closed).await;
    assert!(matches!(
        create(&facts, &input, "ADM1", "vi").await,
        Err(ShipmentError::OrderLocked)
    ));

    let open = new_order("ORD-SHIP3", "BankTransfer", "300000", 1).await;
    let facts = order(&open, None).await.expect("order").expect("exists");
    let mut input = form(&open).await;
    input.plugin_key = FLAT.into();
    assert!(matches!(
        create(&facts, &input, "ADM1", "vi").await,
        Err(ShipmentError::NoProvider)
    ));
}

#[laravel::test(app = shipments_create)]
async fn a_second_booking_waits_for_a_cancel_then_uses_a_new_reference(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let id = new_order("ORD-SHIP4", "BankTransfer", "300000", 1).await;
    let facts = order(&id, None).await.expect("order").expect("exists");
    let input = form(&id).await;
    let first = create(&facts, &input, "ADM1", "vi").await.expect("booked");
    assert!(matches!(
        create(&facts, &input, "ADM1", "vi").await,
        Err(ShipmentError::ActiveExists)
    ));

    cancel(&first, facts.status, "ADM1", "vi").await.expect("cancelled");
    assert!(active(&id).await.expect("active").is_none());
    let second = create(&facts, &input, "ADM1", "vi").await.expect("booked again");
    assert_eq!(second.tracking_number, "T-ORD-SHIP4-2");
}

#[laravel::test(app = shipments_create)]
async fn a_carrier_refusing_to_cancel_keeps_the_shipment(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let id = new_order("ORD-PICKED", "BankTransfer", "300000", 1).await;
    let facts = order(&id, None).await.expect("order").expect("exists");
    let shipment = create(&facts, &form(&id).await, "ADM1", "vi").await.expect("booked");
    let refused = cancel(&shipment, facts.status, "ADM1", "vi").await;
    assert!(matches!(refused, Err(ShipmentError::Carrier(ref e)) if e.message == "already picked up"));
    assert!(active(&id).await.expect("active").is_some(), "still active");
}

#[laravel::test(app = shipments_create)]
async fn the_label_comes_from_the_carrier_through_the_shop(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let id = new_order("ORD-SHIP5", "BankTransfer", "300000", 1).await;
    let facts = order(&id, None).await.expect("order").expect("exists");
    let shipment = create(&facts, &form(&id).await, "ADM1", "vi").await.expect("booked");
    let label = document(&shipment, DocumentType::Label).await.expect("label");
    assert_eq!(label.mime, "application/pdf");
    assert!(String::from_utf8_lossy(&label.content).contains("T-ORD-SHIP5"));
}

#[laravel::test(app = shipments_create)]
async fn a_hand_written_tracking_number_blocks_booking(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let id = new_order("ORD-SHIP6", "BankTransfer", "300000", 1).await;
    let facts = order(&id, None).await.expect("order").expect("exists");
    record_manual(&facts, "VN123<b>", "javascript:alert(1)", "ADM1", "")
        .await
        .expect("manual");
    let manual = active(&id).await.expect("active").expect("manual shipment");
    assert_eq!(
        (manual.plugin_key.as_str(), manual.tracking_url.as_str()),
        ("manual", "")
    );
    assert!(history(&id).await[0].contains("VN123&lt;b&gt;"), "escaped");
    assert!(matches!(
        create(&facts, &form(&id).await, "ADM1", "vi").await,
        Err(ShipmentError::ActiveExists)
    ));
}

#[laravel::test(app = shipments_create)]
async fn a_booking_in_progress_or_a_number_of_another_order_is_refused(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let id = new_order("ORD-SHIP7", "BankTransfer", "300000", 1).await;
    let facts = order(&id, None).await.expect("order").expect("exists");
    let held = laravel::time::ExactDuration::from(Duration::from_secs(60));
    laravel::cache::put("gp247:shipping:booking:ORD-SHIP7", true, held)
        .await
        .expect("lock");
    assert!(matches!(
        create(&facts, &form(&id).await, "ADM1", "vi").await,
        Err(ShipmentError::ActiveExists)
    ));
    laravel::cache::forget("gp247:shipping:booking:ORD-SHIP7")
        .await
        .expect("unlock");

    let first = new_order("ORD-SHIP8", "BankTransfer", "300000", 1).await;
    let facts = order(&first, None).await.expect("order").expect("exists");
    let mut input = form(&first).await;
    input.note = "SHARED".into();
    create(&facts, &input, "ADM1", "vi").await.expect("first booking");
    let second = new_order("ORD-SHIP9", "BankTransfer", "300000", 1).await;
    let facts = order(&second, None).await.expect("order").expect("exists");
    let mut input = form(&second).await;
    input.note = "SHARED".into();
    let refused = create(&facts, &input, "ADM1", "vi").await;
    assert!(matches!(refused, Err(ShipmentError::Carrier(ref e)) if e.code == "tracking_taken"));
}

#[laravel::test(app = shipments_create)]
async fn hand_written_tracking_is_refused_on_a_closed_order_or_a_number_of_another_order(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let closed = new_order("ORD-MAN1", "BankTransfer", "0", 4).await;
    let facts = order(&closed, None).await.expect("order").expect("exists");
    assert!(matches!(
        record_manual(&facts, "VN1", "", "ADM1", "").await,
        Err(ShipmentError::OrderLocked)
    ));
    let a = new_order("ORD-MAN2", "BankTransfer", "0", 1).await;
    let facts_a = order(&a, None).await.expect("order").expect("exists");
    record_manual(&facts_a, "VN-SAME", "", "ADM1", "").await.expect("first");
    let b = new_order("ORD-MAN3", "BankTransfer", "0", 1).await;
    let facts_b = order(&b, None).await.expect("order").expect("exists");
    assert!(matches!(
        record_manual(&facts_b, "VN-SAME", "", "ADM1", "").await,
        Err(ShipmentError::Carrier(_))
    ));
}

#[laravel::test(app = shipments_create)]
async fn a_booking_with_an_invalid_carrier_fee_is_kept_without_that_fee(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    for (id, note) in [("ORD-FEE1", "FEE-NEGATIVE"), ("ORD-FEE2", "FEE-HUGE")] {
        new_order(id, "BankTransfer", "300000", 1).await;
        let facts = order(id, None).await.expect("order").expect("exists");
        let mut input = form(id).await;
        input.note = note.into();
        let shipment = create(&facts, &input, "ADM1", "vi").await.expect("booked");
        assert_eq!(shipment.tracking_number, format!("T-{id}"));
        assert_eq!(shipment.fee, Decimal::from(0), "{note}");
    }
}

/// A shop that does not ask for the country sends its parcels within the country they leave from.
#[laravel::test(app = shipments_create)]
async fn a_parcel_without_a_country_stays_in_the_country_it_leaves_from(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    set_config("1", "shipping_origin_country", "JP").await;
    let id = new_order("ORD-SHIP-JP", "BankTransfer", "0", 1).await;
    db::query!("UPDATE gp247_shop_order SET country = NULL WHERE id = {id}")
        .update()
        .await
        .expect("no country");
    let facts = order(&id, None).await.expect("order").expect("exists");
    let mut input = form(&id).await;
    input.note = "ECHO".into();
    let shipment = create(&facts, &input, "ADM1", "vi").await.expect("booked");
    assert_eq!(shipment.tracking_number, "T-JP-2x500");
}

/// A fraction of a unit is one parcel of that weight, also when the product is no longer in the shop.
#[laravel::test(app = shipments_create)]
async fn a_fraction_of_a_removed_product_is_not_sent_as_whole_pieces(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let id = new_order("ORD-SHIP-KG", "BankTransfer", "0", 1).await;
    db::query!("UPDATE gp247_shop_order_detail SET qty = 2.5 WHERE order_id = {id}")
        .update()
        .await
        .expect("two and a half");
    let mut input = form(&id).await;
    assert_eq!(input.weight_grams, 1250, "2.5 times the default 500 g");
    input.note = "ECHO".into();
    let facts = order(&id, None).await.expect("order").expect("exists");
    let shipment = create(&facts, &input, "ADM1", "vi").await.expect("booked");
    assert_eq!(shipment.tracking_number, "T-VN-1x1250");
}
