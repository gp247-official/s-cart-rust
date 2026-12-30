//! Feature-Test: cash on delivery collects what the order still owes, and a settlement the carrier reports is
//! announced once to the payment ledger — only when the store switched automatic recording on, never above the
//! balance, with a warning line when the carrier amount differs, and not for an order already paid.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-cod
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

mod support;

use gp247_core::admin_shell::application::notices::Notice;
use gp247_core::testing::assert_test_database;
use gp247_shop::shipping::{Money, ShipmentStatus};
use gp247_shop::shop_shipping::application::events::{SOURCE_SYNC, ShipmentCodSettled, apply_events};
use gp247_shop::shop_shipping::application::shipments::{Shipment, create, defaults, order};
use laravel::event;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use support::shipping::{
    CORE_SHIP, event as tracking_event, history, order as new_order, set_config, shipments_create, shipping_on,
};

/// A booked COD shipment of a new order `id` owing `balance`.
async fn booked(id: &str, balance: &str) -> Shipment {
    shipping_on().await;
    new_order(id, "CashPayment", balance, 1).await;
    let facts = order(id, None).await.expect("order").expect("exists");
    let input = defaults(&facts, "vi").await.expect("defaults");
    assert_eq!(
        input.cod_amount,
        balance.parse::<Decimal>().expect("balance"),
        "COD prefilled with the balance"
    );
    create(&facts, &input, "ADM1", "vi").await.expect("booked")
}

/// A delivered event settling `amount` VND.
fn settled(tracking: &str, amount: &str, at: i64) -> gp247_shop::shipping::TrackingEvent {
    let mut e = tracking_event(tracking, Some(ShipmentStatus::Delivered), "done", at);
    e.cod_settled = true;
    e.cod_amount = Some(Money::parse(amount, "VND"));
    e
}

#[laravel::test(app = shipments_create)]
async fn a_settlement_is_announced_once_when_automatic_recording_is_on(_app: Application) {
    assert_test_database().await;
    let shipment = booked("ORD-COD1", "300000").await;
    let events = event::fake();
    apply_events(
        CORE_SHIP,
        vec![settled(
            &shipment.tracking_number,
            "300000",
            laravel::now().timestamp().as_second(),
        )],
        SOURCE_SYNC,
        "vi",
    )
    .await
    .expect("apply");
    events.assert_not_dispatched::<ShipmentCodSettled>();

    set_config("0", "shipping_cod_auto_record", "1").await;
    apply_events(
        CORE_SHIP,
        vec![settled(
            &shipment.tracking_number,
            "300000",
            laravel::now().timestamp().as_second() + 5,
        )],
        SOURCE_SYNC,
        "vi",
    )
    .await
    .expect("apply");
    events.assert_dispatched_where::<ShipmentCodSettled>(|e| {
        e.order_id == "ORD-COD1"
            && e.amount == "300000"
            && e.txn_id == format!("{CORE_SHIP}:{}", shipment.tracking_number)
    });
    apply_events(
        CORE_SHIP,
        vec![settled(
            &shipment.tracking_number,
            "300000",
            laravel::now().timestamp().as_second() + 5,
        )],
        SOURCE_SYNC,
        "vi",
    )
    .await
    .expect("apply");
    events.assert_dispatched_times::<ShipmentCodSettled>(1);
}

#[laravel::test(app = shipments_create)]
async fn more_than_the_balance_records_the_balance_and_warns(_app: Application) {
    assert_test_database().await;
    let shipment = booked("ORD-COD2", "250000").await;
    set_config("0", "shipping_cod_auto_record", "1").await;
    let events = event::fake();
    apply_events(
        CORE_SHIP,
        vec![settled(
            &shipment.tracking_number,
            "300000",
            laravel::now().timestamp().as_second(),
        )],
        SOURCE_SYNC,
        "vi",
    )
    .await
    .expect("apply");
    events.assert_dispatched_where::<ShipmentCodSettled>(|e| e.amount == "250000");
    events.assert_dispatched_where::<Notice>(|notice| notice.id == "ORD-COD2");
    assert_eq!(
        history("ORD-COD2").await.len(),
        3,
        "booked, delivered, and the mismatch warning"
    );
}

#[laravel::test(app = shipments_create)]
async fn cash_for_a_paid_order_is_not_recorded_but_told(_app: Application) {
    assert_test_database().await;
    let shipment = booked("ORD-COD3", "0").await;
    set_config("0", "shipping_cod_auto_record", "1").await;
    let events = event::fake();
    apply_events(
        CORE_SHIP,
        vec![settled(
            &shipment.tracking_number,
            "300000",
            laravel::now().timestamp().as_second(),
        )],
        SOURCE_SYNC,
        "vi",
    )
    .await
    .expect("apply");
    events.assert_not_dispatched::<ShipmentCodSettled>();
    events.assert_dispatched_where::<Notice>(|notice| notice.id == "ORD-COD3");
    assert_eq!(history("ORD-COD3").await.len(), 3, "booked, delivered, and the warning");
}

#[laravel::test(app = shipments_create)]
async fn a_cancelled_shipment_records_no_settlement(_app: Application) {
    assert_test_database().await;
    let shipment = booked("ORD-COD4", "300000").await;
    let facts = order("ORD-COD4", None).await.expect("order").expect("exists");
    gp247_shop::shop_shipping::application::shipments::cancel(&shipment, facts.status, "ADM1", "vi")
        .await
        .expect("cancel");
    set_config("0", "shipping_cod_auto_record", "1").await;
    let events = event::fake();
    apply_events(
        CORE_SHIP,
        vec![settled(
            &shipment.tracking_number,
            "300000",
            laravel::now().timestamp().as_second(),
        )],
        SOURCE_SYNC,
        "vi",
    )
    .await
    .expect("apply");
    events.assert_not_dispatched::<ShipmentCodSettled>();
}
