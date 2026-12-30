//! Feature-Test: shipment status keeps itself up to date — a carrier webhook the carrier authenticates moves the
//! shipment and the order's shipping status with one history line; a forged call writes nothing; a repeated call
//! changes nothing; an unknown tracking number still gets 200; a carrier without webhooks is 404; old events never
//! move a shipment back and a cancelled one stays cancelled; the Sync button and the schedule ask the carrier.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-tracking-webhook
// @aidlc-story US-shop-shipping-shipment-lifecycle
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shipping::ShipmentStatus;
use gp247_shop::shop_shipping::application::events::{SOURCE_SYNC, apply_events, sync, sync_due};
use gp247_shop::shop_shipping::application::shipments::{Shipment, cancel, create, defaults, find, order};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::shipping::{
    CORE_SHIP, WEBHOOK_SECRET, event, event_count, history, order as new_order, shipments_create, shipping_on,
    shipping_status,
};

/// A booked shipment of a new order `id`.
async fn booked(id: &str) -> Shipment {
    shipping_on().await;
    new_order(id, "BankTransfer", "300000", 1).await;
    let facts = order(id, None).await.expect("order").expect("exists");
    let input = defaults(&facts, "vi").await.expect("defaults");
    create(&facts, &input, "ADM1", "vi").await.expect("booked")
}

/// Unix second now.
fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

fn body(tracking: &str, status: &str, at: i64) -> String {
    json!([{ "tracking_number": tracking, "status": status, "provider_status": status, "occurred_at": at }]).to_string()
}

#[laravel::test(app = shipments_create)]
async fn an_authenticated_webhook_moves_the_shipment_and_the_order(app: Application) {
    assert_test_database().await;
    let shipment = booked("ORD-TRK1").await;
    // WHY one time for both calls: the carrier repeats the same event, and a second boundary between the calls would
    // make it a different one.
    let at = now();
    app.post(format!("/shipping/webhook/{CORE_SHIP}"))
        .header("content-type", "application/json")
        .header("x-test-secret", WEBHOOK_SECRET)
        .body(body(&shipment.tracking_number, "in_transit", at))
        .await
        .assert_ok();
    let moved = find(&shipment.id).await.expect("find").expect("exists");
    assert_eq!(
        (moved.status.as_str(), moved.provider_status.as_str()),
        ("in_transit", "in_transit")
    );
    assert_eq!(shipping_status("ORD-TRK1").await, 2);
    let lines = history("ORD-TRK1").await;
    assert!(
        lines
            .last()
            .expect("line")
            .ends_with(&format!("[{CORE_SHIP}:in_transit]")),
        "{lines:?}"
    );

    let before = event_count(&shipment.id).await;
    app.post(format!("/shipping/webhook/{CORE_SHIP}"))
        .header("x-test-secret", WEBHOOK_SECRET)
        .body(body(&shipment.tracking_number, "in_transit", at))
        .await
        .assert_ok();
    assert_eq!(
        event_count(&shipment.id).await,
        before,
        "a repeated call changes nothing"
    );
}

#[laravel::test(app = shipments_create)]
async fn a_forged_webhook_writes_nothing_and_unknown_carriers_are_not_found(app: Application) {
    assert_test_database().await;
    let shipment = booked("ORD-TRK2").await;
    let before = event_count(&shipment.id).await;
    app.post(format!("/shipping/webhook/{CORE_SHIP}"))
        .header("x-test-secret", "guess")
        .body(body(&shipment.tracking_number, "delivered", now()))
        .await
        .assert_status(401);
    assert_eq!(event_count(&shipment.id).await, before);
    assert_eq!(shipping_status("ORD-TRK2").await, 1);
    for key in ["FakeFlat", "NoSuchCarrier", "bad-key"] {
        app.post(format!("/shipping/webhook/{key}"))
            .body("[]")
            .await
            .assert_status(404);
    }
}

#[laravel::test(app = shipments_create)]
async fn an_event_for_an_unknown_shipment_is_acknowledged(app: Application) {
    assert_test_database().await;
    shipping_on().await;
    app.post(format!("/shipping/webhook/{CORE_SHIP}"))
        .header("x-test-secret", WEBHOOK_SECRET)
        .body(body("NOPE-1", "delivered", now()))
        .await
        .assert_ok();
}

#[laravel::test(app = shipments_create)]
async fn old_events_never_move_a_shipment_back_and_cancelled_stays_cancelled(_app: Application) {
    assert_test_database().await;
    let shipment = booked("ORD-TRK3").await;
    let tracking = shipment.tracking_number.clone();
    apply_events(
        CORE_SHIP,
        vec![
            event(&tracking, Some(ShipmentStatus::Delivered), "done", now() + 200),
            event(&tracking, Some(ShipmentStatus::InTransit), "moving", now() + 100),
        ],
        SOURCE_SYNC,
        "vi",
    )
    .await
    .expect("apply");
    let delivered = find(&shipment.id).await.expect("find").expect("exists");
    assert_eq!(delivered.status, "delivered");
    assert_eq!(shipping_status("ORD-TRK3").await, 3);

    let other = booked("ORD-TRK4").await;
    let facts = order("ORD-TRK4", None).await.expect("order").expect("exists");
    cancel(&other, facts.status, "ADM1", "vi").await.expect("cancel");
    apply_events(
        CORE_SHIP,
        vec![event(
            &other.tracking_number,
            Some(ShipmentStatus::Delivered),
            "late",
            1_900_000_000,
        )],
        SOURCE_SYNC,
        "vi",
    )
    .await
    .expect("apply");
    assert_eq!(
        find(&other.id).await.expect("find").expect("exists").status,
        "cancelled"
    );
}

#[laravel::test(app = shipments_create)]
async fn the_sync_button_and_the_schedule_ask_the_carrier(_app: Application) {
    assert_test_database().await;
    let shipment = booked("ORD-TRK5").await;
    let applied = sync(&shipment, "vi").await.expect("sync");
    assert_eq!(applied, 1);
    let synced = find(&shipment.id).await.expect("find").expect("exists");
    assert_eq!(synced.status, "in_transit");
    assert!(synced.last_synced_at.is_some());

    let due = booked("ORD-TRK6").await;
    let id = due.id.as_str();
    db::query!(
        "UPDATE gp247_shop_shipment SET last_synced_at = LOCALTIMESTAMP(0) - INTERVAL '2 hours' WHERE id = {id}"
    )
    .update()
    .await
    .expect("age");
    sync_due("vi").await.expect("scheduled sync");
    assert_eq!(find(id).await.expect("find").expect("exists").status, "in_transit");
}

#[laravel::test(app = shipments_create)]
async fn a_time_far_in_the_future_does_not_freeze_the_shipment(_app: Application) {
    assert_test_database().await;
    let shipment = booked("ORD-TRK7").await;
    let tracking = shipment.tracking_number.clone();
    apply_events(
        CORE_SHIP,
        vec![event(&tracking, Some(ShipmentStatus::PickedUp), "picked", now() * 1000)],
        SOURCE_SYNC,
        "vi",
    )
    .await
    .expect("apply");
    apply_events(
        CORE_SHIP,
        vec![event(&tracking, Some(ShipmentStatus::InTransit), "moving", now() + 60)],
        SOURCE_SYNC,
        "vi",
    )
    .await
    .expect("apply");
    assert_eq!(
        find(&shipment.id).await.expect("find").expect("exists").status,
        "in_transit"
    );
}

#[laravel::test(app = shipments_create)]
async fn a_webhook_verified_for_one_store_does_not_move_another_store(app: Application) {
    assert_test_database().await;
    let shipment = booked("ORD-TRK8").await;
    app.post(format!("/shipping/webhook/{CORE_SHIP}"))
        .header("x-test-secret", WEBHOOK_SECRET)
        .header("x-test-store", "STO-01JFAKE0000000000000000002")
        .body(body(&shipment.tracking_number, "delivered", now()))
        .await
        .assert_ok();
    assert_eq!(
        find(&shipment.id).await.expect("find").expect("exists").status,
        "pending"
    );
    app.post(format!("/shipping/webhook/{CORE_SHIP}"))
        .header("x-test-secret", WEBHOOK_SECRET)
        .header("x-test-store", "1")
        .body(body(&shipment.tracking_number, "delivered", now()))
        .await
        .assert_ok();
    assert_eq!(
        find(&shipment.id).await.expect("find").expect("exists").status,
        "delivered"
    );
}

#[laravel::test(app = shipments_create)]
async fn a_sync_only_moves_the_shipment_it_asked_about(_app: Application) {
    assert_test_database().await;
    let other = booked("ORD-SYNC-OTHER").await;
    let asked = booked("ORD-TRK9").await;
    sync(&asked, "vi").await.expect("sync");
    assert_eq!(
        find(&asked.id).await.expect("find").expect("exists").status,
        "in_transit"
    );
    assert_eq!(
        find(&other.id).await.expect("find").expect("exists").status,
        "pending",
        "untouched"
    );
}

#[laravel::test(app = shipments_create)]
async fn an_event_with_an_invalid_fee_still_moves_the_shipment_and_keeps_the_known_fee(app: Application) {
    assert_test_database().await;
    for (id, fee) in [("ORD-TRK10", "-1"), ("ORD-TRK11", "10000000000000")] {
        let shipment = booked(id).await;
        let events = json!([{ "tracking_number": shipment.tracking_number, "status": "in_transit", "provider_status": "in_transit", "occurred_at": now(), "fee": { "amount": fee, "currency": "VND" } }]);
        app.post(format!("/shipping/webhook/{CORE_SHIP}"))
            .header("x-test-secret", WEBHOOK_SECRET)
            .body(events.to_string())
            .await
            .assert_ok();
        let moved = find(&shipment.id).await.expect("find").expect("exists");
        assert_eq!(
            (moved.status.as_str(), &moved.fee),
            ("in_transit", &shipment.fee),
            "{fee}"
        );
    }
}
