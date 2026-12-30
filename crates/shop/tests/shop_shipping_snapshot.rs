//! Feature-Test: the shipping price on the order is the price the shopper chose — the chosen rate is taken from the
//! visit's quote, a changed cart or address is quoted again, an expired rate keeps its price when the carrier is
//! silent, and an order whose carrier no longer quotes is refused rather than shipped for free.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-rate-snapshot
// @aidlc-adr ADR-shop-shipping-rate-quote-and-snapshot

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_shipping::application::rate_service::{QuoteScope, quote_with, resolve_for_order, resolve_with};
use gp247_shop::shop_shipping::application::request::request_hash;
use gp247_shop::shop_shipping::domain::rate::RateSnapshot;
use laravel::testing::prelude::*;
use support::shipping::{BROKEN, FAST, create, goods, hanoi, request, shipping_on, snapshot, vnd};

/// The road rate of `FakeFast` for the default request, chosen in the visit `scope`.
async fn chosen(scope: &QuoteScope) -> RateSnapshot {
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(scope, &ask, &vnd(), snapshot(&[FAST]), true)
        .await
        .expect("quote");
    quote.rate("FakeFast:road").cloned().expect("road rate")
}

#[laravel::test(app = create)]
async fn the_order_stores_the_rate_the_shopper_chose(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let scope = QuoteScope::new("snap1");
    let rate = chosen(&scope).await;
    let committed = request(hanoi(), vec![goods(500, 1)]);
    let charged = resolve_for_order(&scope, rate.clone(), &committed, &vnd())
        .await
        .expect("resolve");
    assert_eq!(charged.as_ref(), Some(&rate), "a valid rate is charged as chosen");
    let json: serde_json::Value = serde_json::from_str(&rate.to_order_json()).expect("json");
    assert_eq!(json.as_object().expect("object").len(), 15);
    assert_eq!(json["plugin_key"], FAST);
    assert_eq!(json["service_code"], "road");
    assert_eq!(json["provider_amount"]["currency"], "VND");
}

#[laravel::test(app = create)]
async fn an_order_whose_address_changed_and_finds_no_rate_is_refused(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let scope = QuoteScope::new("snap2");
    let rate = chosen(&scope).await;
    let mut moved = hanoi();
    moved.province = "Đà Nẵng".into();
    let committed = request(moved, vec![goods(500, 1)]);
    // WHY: the carriers of the process run here and none is on, so the changed request finds no rate.
    let charged = resolve_for_order(&scope, rate, &committed, &vnd())
        .await
        .expect("resolve");
    assert_eq!(charged, None, "the order is refused, never shipped for free");
}

/// An expired rate of `carrier`, and what is charged for it with the carriers `running` on.
async fn after_expiry(visit: &str, carrier: &str, running: &[&str]) -> (RateSnapshot, Option<RateSnapshot>) {
    let scope = QuoteScope::new(visit);
    let mut rate = chosen(&scope).await;
    rate.expires_at = 0;
    rate.plugin_key = carrier.into();
    let committed = request(hanoi(), vec![goods(500, 1)]);
    assert_eq!(rate.request_hash, request_hash(&committed));
    let charged = resolve_with(&scope, rate.clone(), &committed, &vnd(), snapshot(running))
        .await
        .expect("resolve");
    (rate, charged)
}

#[laravel::test(app = create)]
async fn an_expired_rate_keeps_its_price_when_the_carrier_is_silent(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let (rate, charged) = after_expiry("snap3", BROKEN, &[BROKEN]).await;
    assert_eq!(charged, Some(rate), "an outage keeps the shopper's price");
}

/// A carrier the shop turned off since is not charged for: the shopper chooses again.
#[laravel::test(app = create)]
async fn an_expired_rate_of_a_carrier_turned_off_is_refused(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let (_, charged) = after_expiry("snap4", FAST, &[]).await;
    assert_eq!(charged, None);
}
