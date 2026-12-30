//! Feature-Test: an external carrier that stops answering is hidden after three unanswered calls, also when the site
//! owner makes the shop wait less than the time the `shipping_v1` contract gives a service — whichever operation hangs.
//! One that answers late but within its contract is waited for.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-story US-plugin-manager-external-service-registration

mod support;

use std::time::Duration;

use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::lifecycle;
use gp247_shop::shipping::DocumentType;
use gp247_shop::shop_shipping::application::events::sync;
use gp247_shop::shop_shipping::application::rate_service::{Quote, QuoteScope, quote_with};
use gp247_shop::shop_shipping::application::shipments::{self, Shipment, ShipmentError, defaults, order};
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::json;
use support::external::{LOCAL, SERVICE, SERVICE_ID, configure, create, manifest};
use support::shipping::{goods, hanoi, order as new_order, request, shipping_on, vnd};
use support::silent_service::{LateAnswer, SilentService};

/// A shop whose owner lowered both waiting times below what the contract gives a service.
fn impatient() -> Application {
    configure()
        .with_env("GP247_SHIPPING_PROVIDER_TIMEOUT_MS", "1500")
        .with_env("GP247_SHIPPING_BOOKING_TIMEOUT_MS", "1500")
        .create()
}

/// The running carrier service that never answers.
async fn silent_carrier() -> SilentService {
    assert_test_database().await;
    shipping_on().await;
    let service = SilentService::start(&manifest(&["shipments", "tracking", "documents", "cancel"]));
    service.register(SERVICE).await;
    service
}

/// What the shopper of session `token` is offered now.
async fn offered_to(token: &str) -> Quote {
    let running = lifecycle().await.active().current().await;
    let request = request(hanoi(), vec![goods(500, 1)]);
    quote_with(&QuoteScope::new(token), &request, &vnd(), running, true)
        .await
        .expect("quote")
}

/// Asserts that the next shopper is offered the other carrier only and that the hidden service is not called.
async fn assert_hidden(service: &SilentService) {
    let calls = service.asked().len();
    let quote = offered_to("next-shopper").await;
    assert!(quote.rate(LOCAL).is_some(), "the other carrier is still offered");
    assert!(
        !quote.errors.contains_key(SERVICE_ID),
        "three unanswered calls hide the service"
    );
    assert_eq!(service.asked().len(), calls, "a hidden service is not called");
}

/// A shipment already booked at the service.
fn booked() -> Shipment {
    Shipment {
        id: "SHP-HANG".into(),
        order_id: "ORD-HANG".into(),
        store_id: "1".into(),
        plugin_key: SERVICE_ID.into(),
        service_code: String::new(),
        tracking_number: "CLOUD-HANG".into(),
        tracking_url: String::new(),
        provider_reference: String::new(),
        status: "pending".into(),
        provider_status: String::new(),
        fee: Decimal::from(0),
        cod_amount: Decimal::from(0),
        currency: "VND".into(),
        weight_grams: 500,
        meta: "{}".into(),
        last_synced_at: None,
        cancelled_at: None,
        created_at: None,
    }
}

/// Asserts that the carrier's own failure came back.
fn assert_carrier_failed<T: std::fmt::Debug>(result: Result<T, ShipmentError>) {
    assert!(matches!(result, Err(ShipmentError::Carrier(_))), "{result:?}");
}

#[laravel::test(app = impatient)]
async fn a_carrier_service_that_leaves_three_quotes_unanswered_is_no_longer_offered(_app: Application) {
    let service = silent_carrier().await;

    for token in ["shopper-1", "shopper-2", "shopper-3"] {
        let quote = offered_to(token).await;
        assert!(quote.rate(LOCAL).is_some(), "the checkout keeps the other carrier");
        assert!(quote.errors.contains_key(SERVICE_ID), "asked and left out");
    }

    assert_hidden(&service).await;
}

#[laravel::test(app = impatient)]
async fn a_carrier_service_that_leaves_a_booking_and_a_label_unanswered_is_no_longer_offered(_app: Application) {
    let service = silent_carrier().await;
    new_order("ORD-HANG", "BankTransfer", "300000", 1).await;
    let facts = order("ORD-HANG", None).await.expect("order").expect("exists");
    let input = defaults(&facts, "vi").await.expect("defaults");

    // A booking first asks for the form fields of the carrier: two calls.
    assert_carrier_failed(shipments::create(&facts, &input, "ADM1", "vi").await);
    assert_carrier_failed(shipments::document(&booked(), DocumentType::Label).await);

    assert_hidden(&service).await;
}

#[laravel::test(app = impatient)]
async fn a_carrier_service_that_leaves_tracking_and_cancels_unanswered_is_no_longer_offered(_app: Application) {
    let service = silent_carrier().await;
    new_order("ORD-HANG", "BankTransfer", "300000", 1).await;
    let facts = order("ORD-HANG", None).await.expect("order").expect("exists");

    assert_carrier_failed(sync(&booked(), "vi").await);
    for _ in 0..2 {
        assert_carrier_failed(shipments::cancel(&booked(), facts.status, "ADM1", "vi").await);
    }

    assert_hidden(&service).await;
}

#[laravel::test(app = create)]
async fn tracking_that_takes_a_service_six_of_its_ten_seconds_is_waited_for(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let late = LateAnswer {
        path: "/shipping/shipments/track",
        after: Duration::from_secs(6),
        body: json!({ "events": [] }),
    };
    let service = SilentService::answering_late(&manifest(&["shipments", "tracking"]), late);
    service.register(SERVICE).await;

    let synced = sync(&booked(), "vi").await;

    assert_eq!(synced.expect("the answer is within the contract"), 0, "no news");
    assert_eq!(service.asked(), ["/shipping/shipments/track"], "asked once");
}

#[laravel::test(app = create)]
async fn a_carrier_service_that_never_answers_tracking_is_no_longer_offered_under_the_default_limits(
    _app: Application,
) {
    let service = silent_carrier().await;
    let shipment = booked();

    // WHY one after the other: the test runs in one transaction, so only the waiting may overlap.
    let (one, two, three) = tokio::join!(
        sync(&shipment, "vi"),
        async {
            service.received(1).await;
            sync(&shipment, "vi").await
        },
        async {
            service.received(2).await;
            sync(&shipment, "vi").await
        },
    );

    for result in [one, two, three] {
        assert_carrier_failed(result);
    }
    assert_hidden(&service).await;
}
