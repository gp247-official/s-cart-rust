//! Feature-Test: a carrier integrated as an external service quotes through the core's signed client under the shared
//! `shipping_v1` contract, its rate is converted and frozen like any carrier's, a failing service leaves the checkout
//! with the other carriers, only the operations its manifest declares are offered, and a booking made through the
//! service is moved by the tracking events the service pushes back (once). A quote does not tell the service who the
//! shopper is; a booking does. One run of the schedule asks about a bounded number of shipments. What the service
//! answers can neither forge nor flood a line of the log.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

mod support;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::events::ServiceWebhookReceived;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::lifecycle;
use gp247_shop::shop_shipping::application::events::sync_due;
use gp247_shop::shop_shipping::application::providers::{ShippingProviders, capabilities};
use gp247_shop::shop_shipping::application::rate_service::{QuoteScope, RATE_INVALID, UNAVAILABLE, quote_with};
use gp247_shop::shop_shipping::application::request::request_hash;
use gp247_shop::shop_shipping::application::shipments::{self, defaults, find, order};
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use support::external::{FakeShipping, LOCAL, SERVICE, SERVICE_ID, create, fake, registered};
use support::log::LogLines;
use support::shipping::{goods, hanoi, order as new_order, request, shipping_on, shipping_status, vnd};

#[laravel::test(app = create)]
async fn an_external_service_quotes_through_the_signed_client_like_any_carrier(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let service = Arc::new(FakeShipping::default());
    let http = fake(&service, &["shipments", "tracking"]);
    registered().await;
    let running = lifecycle().await.active().current().await;

    let quote = quote_with(
        &QuoteScope::new("svc1"),
        &request(hanoi(), vec![goods(500, 1)]),
        &vnd(),
        running,
        true,
    )
    .await
    .expect("quote");
    let cloud = quote.rate(SERVICE_ID).expect("the service is quoted");
    assert_eq!(cloud.display_amount, Decimal::from(37_500), "USD 1.5 converted once");
    assert!(cloud.to_order_json().contains("\"plugin_key\":\"svc:ShipCloud\""));
    assert!(quote.rate(LOCAL).is_some());
    http.assert_sent(|r| r.url().ends_with("/shipping/rates") && r.header("x-gp247-service") == Some(SERVICE));
}

#[laravel::test(app = create)]
async fn when_the_service_fails_the_checkout_keeps_the_other_carriers(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let service = Arc::new(FakeShipping::default());
    let _http = fake(&service, &[]);
    registered().await;
    service.failing.store(true, Ordering::SeqCst);
    let running = lifecycle().await.active().current().await;

    let quote = quote_with(
        &QuoteScope::new("svc2"),
        &request(hanoi(), vec![goods(500, 1)]),
        &vnd(),
        running,
        true,
    )
    .await
    .expect("a failing service never fails the quote");
    assert!(quote.rate(LOCAL).is_some(), "the checkout still has a carrier");
    assert!(quote.rate(SERVICE_ID).is_none());
    assert_eq!(quote.errors[SERVICE_ID][0].code, UNAVAILABLE);
}

#[laravel::test(app = create)]
async fn a_negative_rate_of_an_external_service_is_never_offered(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let service = Arc::new(FakeShipping::default());
    *service.amount.lock().expect("amount") = Some("-2");
    let _http = fake(&service, &[]);
    registered().await;
    let running = lifecycle().await.active().current().await;

    let quote = quote_with(
        &QuoteScope::new("svc3"),
        &request(hanoi(), vec![goods(500, 1)]),
        &vnd(),
        running,
        true,
    )
    .await
    .expect("quote");
    assert!(quote.rate(SERVICE_ID).is_none(), "{:?}", quote.rates);
    assert!(quote.rate(LOCAL).is_some(), "the other carrier stays");
    assert_eq!(quote.errors[SERVICE_ID][0].code, RATE_INVALID);
}

#[laravel::test(app = create)]
async fn asking_an_external_service_for_rates_leaves_out_the_shopper_contact_details(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let service = Arc::new(FakeShipping::default());
    let _http = fake(&service, &[]);
    registered().await;
    let running = lifecycle().await.active().current().await;
    let mut ask = request(hanoi(), vec![goods(500, 1)]);
    ask.destination.line2 = "Tầng 3".into();
    ask.destination.email = "b@example.test".into();
    ask.destination.codes.components.insert("ward".into(), "00004".into());

    let quote = quote_with(&QuoteScope::new("svc4"), &ask, &vnd(), running, true)
        .await
        .expect("quote");
    let sent = service.last_body("/shipping/rates");
    for field in ["name", "phone", "email", "line1", "line2"] {
        assert_eq!(sent["destination"][field], "", "{field} is sent empty, not left out");
    }
    assert_eq!(sent["destination"]["country"], "VN");
    assert_eq!(sent["destination"]["province"], "Hà Nội");
    assert_eq!(sent["destination"]["ward"], "Phường Ba Đình");
    assert_eq!(sent["destination"]["codes"]["components"]["ward"], "00004");
    assert_eq!(
        sent["origin"],
        serde_json::to_value(&ask.origin).expect("json"),
        "the shop's own address is sent in full"
    );
    let cloud = quote.rate(SERVICE_ID).expect("quoted");
    assert_eq!(
        cloud.request_hash,
        request_hash(&ask),
        "the choice still matches the checkout"
    );
}

#[laravel::test(app = create)]
async fn booking_through_an_external_service_sends_the_full_recipient(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let service = Arc::new(FakeShipping::default());
    let _http = fake(&service, &["shipments"]);
    registered().await;
    new_order("ORD-SVC3", "BankTransfer", "300000", 1).await;
    let facts = order("ORD-SVC3", None).await.expect("order").expect("exists");
    let mut input = defaults(&facts, "vi").await.expect("defaults");
    input.name = "Nguyễn Văn B".into();
    input.phone = "0912345678".into();
    input.address = "1 Hoàng Diệu".into();
    shipments::create(&facts, &input, "ADM1", "vi").await.expect("booked");
    let sent = service.last_body("/shipping/shipments");
    assert_eq!(sent["destination"]["name"], "Nguyễn Văn B");
    assert_eq!(sent["destination"]["phone"], "0912345678");
    assert_eq!(sent["destination"]["line1"], "1 Hoàng Diệu");
}

/// A text that would add a line of its own to the log, colour the terminal and fill the disk.
fn hostile() -> String {
    format!("X1\n2026-12-22 ERROR forged\r\u{1b}[31m{}", "z".repeat(5_000))
}

/// Fails when `line` holds more than one short line of plain text.
fn assert_one_short_line(line: &str) {
    assert!(
        line.contains("X1"),
        "the start of the text helps the administrator: {line}"
    );
    assert!(!line.chars().any(char::is_control), "{line:?}");
    assert!(line.chars().count() < 600, "{} characters", line.chars().count());
}

#[laravel::test(app = create)]
async fn a_quote_of_a_service_cannot_forge_or_flood_the_log(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let service = Arc::new(FakeShipping::default());
    let _http = fake(&service, &[]);
    registered().await;
    let running = lifecycle().await.active().current().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let (log, _guard) = LogLines::capture();

    *service.currency.lock().expect("currency") = Some(hostile());
    quote_with(&QuoteScope::new("svc5"), &ask, &vnd(), Arc::clone(&running), true)
        .await
        .expect("quote");
    assert_one_short_line(&log.line("currency the shop does not have"));

    service
        .refused
        .lock()
        .expect("refused")
        .push(("/shipping/rates", hostile()));
    quote_with(&QuoteScope::new("svc6"), &ask, &vnd(), running, true)
        .await
        .expect("quote");
    assert_one_short_line(&log.line("shipping provider failed"));
}

#[laravel::test(app = create)]
async fn a_failed_sync_or_cancel_at_a_service_cannot_forge_or_flood_the_log(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let service = Arc::new(FakeShipping::default());
    let _http = fake(&service, &["shipments", "tracking", "cancel"]);
    registered().await;
    new_order("ORD-SVC4", "BankTransfer", "300000", 1).await;
    let facts = order("ORD-SVC4", None).await.expect("order").expect("exists");
    let input = defaults(&facts, "vi").await.expect("defaults");
    let shipment = shipments::create(&facts, &input, "ADM1", "vi").await.expect("booked");
    let id = shipment.id.as_str();
    db::query!(
        "UPDATE gp247_shop_shipment SET last_synced_at = LOCALTIMESTAMP(0) - INTERVAL '2 hours' WHERE id = {id}"
    )
    .update()
    .await
    .expect("age");
    let (log, _guard) = LogLines::capture();
    service.refused.lock().expect("refused").extend([
        ("/shipping/shipments/track", hostile()),
        ("/shipping/shipments/cancel", hostile()),
    ]);
    sync_due("vi").await.expect("scheduled sync");
    assert_one_short_line(&log.line("scheduled tracking sync failed"));

    // A tracking number the shop cannot store: the booking is taken back at the service, which refuses.
    *service.tracking.lock().expect("tracking") = Some("T".repeat(300));
    new_order("ORD-SVC5", "BankTransfer", "300000", 1).await;
    let facts = order("ORD-SVC5", None).await.expect("order").expect("exists");
    let input = defaults(&facts, "vi").await.expect("defaults");
    assert!(shipments::create(&facts, &input, "ADM1", "vi").await.is_err());
    assert_one_short_line(&log.line("still open at the carrier"));
}

#[laravel::test(app = create)]
async fn one_run_of_the_schedule_asks_about_fifty_shipments_even_when_the_carrier_refuses(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let service = Arc::new(FakeShipping::default());
    let _http = fake(&service, &["shipments", "tracking"]);
    registered().await;
    new_order("ORD-SVC6", "BankTransfer", "300000", 1).await;
    db::query!(
        "INSERT INTO gp247_shop_shipment (id, order_id, plugin_key, tracking_number, status, store_id, created_at, updated_at) SELECT 'SHP-' || n, 'ORD-SVC6', {SERVICE_ID}, 'CLOUD-' || n, 'in_transit', '1', LOCALTIMESTAMP(0), LOCALTIMESTAMP(0) FROM generate_series(1, 60) AS n"
    )
    .insert()
    .await
    .expect("insert shipments");
    let refusal = ("/shipping/shipments/track", "not_ready".to_string());
    service.refused.lock().expect("refused").push(refusal);
    let asked = || {
        let calls = service.calls.lock().expect("calls");
        calls.iter().filter(|path| path.ends_with("/track")).count()
    };

    assert_eq!(sync_due("vi").await.expect("first run"), 0, "nothing synced");
    assert_eq!(asked(), 50);
    sync_due("vi").await.expect("next run");
    assert_eq!(asked(), 60, "the next run asks about the others");
}

#[laravel::test(app = create)]
async fn only_the_operations_a_service_declares_are_offered(_app: Application) {
    assert_test_database().await;
    let service = Arc::new(FakeShipping::default());
    let _http = fake(&service, &["shipments", "tracking", "cod"]);
    registered().await;
    let running = lifecycle().await.active().current().await;
    let providers = laravel::resolve::<ShippingProviders>().await.expect("providers");
    let entry = providers
        .find(&StoreId::root(), &running, SERVICE_ID)
        .expect("service runs");
    let offered = capabilities(&entry, &running);
    assert!(offered.shipments && offered.tracking && offered.cod);
    assert!(!offered.cancel && !offered.documents && !offered.webhook);
}

#[laravel::test(app = create)]
async fn a_booking_through_the_service_is_moved_by_the_events_it_pushes(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let service = Arc::new(FakeShipping::default());
    let _http = fake(&service, &["shipments", "tracking", "webhook"]);
    registered().await;
    new_order("ORD-SVC1", "BankTransfer", "300000", 1).await;
    let facts = order("ORD-SVC1", None).await.expect("order").expect("exists");
    let input = defaults(&facts, "vi").await.expect("defaults");
    assert_eq!(input.plugin_key, SERVICE_ID, "the only carrier that books");
    let shipment = shipments::create(&facts, &input, "ADM1", "vi")
        .await
        .expect("booked through the service");
    assert_eq!(
        (shipment.tracking_number.as_str(), shipment.currency.as_str()),
        ("CLOUD-ORD-SVC1", "USD")
    );

    let message = ServiceWebhookReceived {
        key: SERVICE.into(),
        capability: "shipping".into(),
        event: "tracking".into(),
        payload: serde_json::json!({ "events": [{ "tracking_number": "CLOUD-ORD-SVC1", "status": "delivered", "provider_status": "done", "occurred_at": 1_900_000_000_i64 }] }).to_string(),
        nonce: "n1".into(),
    };
    message.clone().dispatch().await.expect("listener");
    message.dispatch().await.expect("listener again");
    assert_eq!(
        find(&shipment.id).await.expect("find").expect("exists").status,
        "delivered"
    );
    assert_eq!(shipping_status("ORD-SVC1").await, 3);
    let other = ServiceWebhookReceived {
        key: SERVICE.into(),
        capability: "payment".into(),
        event: "tracking".into(),
        payload: "{}".into(),
        nonce: "n2".into(),
    };
    other.dispatch().await.expect("other capabilities are ignored");
}

#[laravel::test(app = create)]
async fn the_service_answers_documents_tracking_and_cancel_for_its_shipments(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let service = Arc::new(FakeShipping::default());
    let _http = fake(&service, &["shipments", "tracking", "documents", "cancel"]);
    registered().await;
    new_order("ORD-SVC2", "BankTransfer", "300000", 1).await;
    let facts = order("ORD-SVC2", None).await.expect("order").expect("exists");
    let input = defaults(&facts, "vi").await.expect("defaults");
    let shipment = shipments::create(&facts, &input, "ADM1", "vi").await.expect("booked");

    let label = shipments::document(&shipment, gp247_shop::shipping::DocumentType::Label)
        .await
        .expect("label");
    assert_eq!(label.content, b"%PDF-test");
    gp247_shop::shop_shipping::application::events::sync(&shipment, "vi")
        .await
        .expect("sync");
    assert_eq!(
        find(&shipment.id).await.expect("find").expect("exists").status,
        "delivered"
    );
    let current = find(&shipment.id).await.expect("find").expect("exists");
    shipments::cancel(&current, facts.status, "ADM1", "vi")
        .await
        .expect("cancel");
    assert_eq!(
        find(&shipment.id).await.expect("find").expect("exists").status,
        "cancelled"
    );
    let calls = service.calls.lock().expect("calls").clone();
    for path in [
        "/shipping/shipments",
        "/shipping/shipments/document",
        "/shipping/shipments/track",
        "/shipping/shipments/cancel",
    ] {
        assert!(calls.iter().any(|c| c.ends_with(path)), "{path} in {calls:?}");
    }
}
