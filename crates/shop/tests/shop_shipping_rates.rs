//! Feature-Test: at checkout the shopper sees every delivery service priced for their address and parcel, cheapest
//! first; a slow carrier does not hold the step, a quote is asked once per visit, a rate in an unknown currency is
//! dropped, an address picked from the catalogue carries its codes, and nothing is offered when shipping is off. What
//! a carrier answers outside the limits of the contract is dropped, cut or hidden, and never spoils the rest.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-checkout-rates
// @aidlc-story US-LW-total-method-currency-contract
// @aidlc-story US-shop-shipping-address-codes
// @aidlc-story US-shop-shipping-rate-snapshot
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-adr ADR-shop-shipping-rate-quote-and-snapshot

mod support;

use std::sync::atomic::Ordering;
use std::time::Instant;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_shipping::application::rate_service::{
    CURRENCY_UNKNOWN, QuoteScope, RATE_INVALID, quote_with, view_rows,
};
use gp247_shop::shop_shipping::application::request::request_hash;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use support::shipping::{
    COUNTED, COUNTED_CALLS, EDGE, FAST, FLAT, LASTING, MALFORMED, MANY, NEGATIVE, OTHER_STORE, SLOW, UNSTORABLE, WORDY,
    YEN, create, goods, hanoi, request, set_config, shipping_on, snapshot, vnd,
};

#[laravel::test(app = create)]
async fn the_shopper_sees_every_service_for_the_address_cheapest_first(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(600, 2)]);
    let quote = quote_with(&QuoteScope::new("rates1"), &ask, &vnd(), snapshot(&[FAST, FLAT]), true)
        .await
        .expect("quote");
    let ids: Vec<&str> = quote.rates.iter().map(|r| r.rate_id.as_str()).collect();
    assert_eq!(ids, ["FakeFast:road", "FakeFast:fly", "FakeFlat"]);
    // WHY: 1.2 kg rounds up to 2 kg at the carrier; USD 2 at 0.00004 per VND is 50 000 VND.
    assert_eq!(quote.rates[0].display_amount, Decimal::from(32_000));
    assert_eq!(quote.rates[2].display_amount, Decimal::from(50_000));
    let rows = view_rows(&quote);
    assert_eq!((rows[0].eta.as_str(), rows[0].plugin.as_str()), ("2–4", FAST));
}

#[laravel::test(app = create)]
async fn a_carrier_that_does_not_answer_in_time_does_not_hold_the_checkout(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let started = Instant::now();
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(&QuoteScope::new("rates2"), &ask, &vnd(), snapshot(&[FAST, SLOW]), true)
        .await
        .expect("quote");
    assert!(started.elapsed().as_secs() < 10, "the time limit cuts the slow carrier");
    assert!(quote.rates.iter().any(|r| r.plugin_key == FAST));
    assert!(quote.errors.contains_key(SLOW));
}

#[laravel::test(app = create)]
async fn quoting_again_in_the_same_visit_does_not_call_the_carrier_again(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let before = COUNTED_CALLS.load(Ordering::SeqCst);
    for _ in 0..3 {
        quote_with(&QuoteScope::new("rates3"), &ask, &vnd(), snapshot(&[COUNTED]), true)
            .await
            .expect("quote");
    }
    assert_eq!(COUNTED_CALLS.load(Ordering::SeqCst) - before, 1);
    quote_with(
        &QuoteScope::new("rates3other"),
        &ask,
        &vnd(),
        snapshot(&[COUNTED]),
        true,
    )
    .await
    .expect("quote");
    assert_eq!(
        COUNTED_CALLS.load(Ordering::SeqCst) - before,
        2,
        "another visit asks again"
    );
}

#[laravel::test(app = create)]
async fn a_rate_in_a_currency_the_shop_does_not_have_is_dropped(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(&QuoteScope::new("rates4"), &ask, &vnd(), snapshot(&[YEN]), true)
        .await
        .expect("quote");
    assert!(quote.rates.is_empty());
    assert_eq!(quote.errors[YEN][0].code, CURRENCY_UNKNOWN);
}

#[laravel::test(app = create)]
async fn a_negative_rate_is_dropped_and_the_valid_ones_and_other_carriers_stay(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(
        &QuoteScope::new("rates7"),
        &ask,
        &vnd(),
        snapshot(&[NEGATIVE, FLAT]),
        true,
    )
    .await
    .expect("quote");
    let ids: Vec<&str> = quote.rates.iter().map(|r| r.rate_id.as_str()).collect();
    assert_eq!(ids, ["FakeNegative:road", "FakeFlat"]);
    let codes: Vec<&str> = quote.errors[NEGATIVE].iter().map(|e| e.code.as_str()).collect();
    assert_eq!(codes, [RATE_INVALID, RATE_INVALID]);
}

#[laravel::test(app = create)]
async fn a_rate_the_order_cannot_store_is_dropped(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(&QuoteScope::new("rates8"), &ask, &vnd(), snapshot(&[UNSTORABLE]), true)
        .await
        .expect("quote");
    let ids: Vec<&str> = quote.rates.iter().map(|r| r.rate_id.as_str()).collect();
    assert_eq!(ids, ["FakeUnstorable:road"]);
    assert_eq!(quote.errors[UNSTORABLE].len(), 3);
    assert!(quote.errors[UNSTORABLE].iter().all(|e| e.code == RATE_INVALID));
}

#[laravel::test(app = create)]
async fn a_free_rate_and_the_largest_storable_values_are_kept(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(&QuoteScope::new("rates9"), &ask, &vnd(), snapshot(&[EDGE]), true)
        .await
        .expect("quote");
    let amounts: Vec<Decimal> = quote.rates.iter().map(|r| r.display_amount.clone()).collect();
    assert_eq!(amounts, [Decimal::from(0), Decimal::from(9_999_999_999_999_i64)]);
    assert!(quote.errors.is_empty());
}

#[laravel::test(app = create)]
async fn at_most_twenty_rates_and_five_problems_of_a_carrier_are_kept(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(&QuoteScope::new("rates10"), &ask, &vnd(), snapshot(&[MANY]), true)
        .await
        .expect("quote");
    assert_eq!(quote.rates.len(), 20);
    assert!(quote.rate("FakeMany:s19").is_some(), "the first ones the carrier sent");
    assert!(quote.rate("FakeMany:s20").is_none());
    assert_eq!(quote.errors[MANY].len(), 5);
    assert!(quote.errors[MANY].iter().all(|e| e.message.chars().count() == 200));
}

#[laravel::test(app = create)]
async fn a_rate_with_a_malformed_service_code_or_amount_is_dropped(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(
        &QuoteScope::new("rates11"),
        &ask,
        &vnd(),
        snapshot(&[MALFORMED, FLAT]),
        true,
    )
    .await
    .expect("quote");
    let mut ids: Vec<&str> = quote.rates.iter().map(|r| r.rate_id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["FakeFlat", "FakeMalformed", "FakeMalformed:Road_2-day"]);
    let codes: Vec<&str> = quote.errors[MALFORMED].iter().map(|e| e.code.as_str()).collect();
    assert_eq!(codes, [RATE_INVALID; 4]);
}

#[laravel::test(app = create)]
async fn an_overlong_title_is_cut_and_an_impossible_delivery_time_is_hidden(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(&QuoteScope::new("rates12"), &ask, &vnd(), snapshot(&[WORDY]), true)
        .await
        .expect("quote");
    let rows = view_rows(&quote);
    assert_eq!(rows[0].title, "đ".repeat(120));
    let etas: Vec<&str> = rows.iter().map(|r| r.eta.as_str()).collect();
    assert_eq!(etas, ["", "", "", "2–365"], "every service stays on offer");
}

#[laravel::test(app = create)]
async fn a_quote_is_never_valid_for_more_than_a_day(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(&QuoteScope::new("rates13"), &ask, &vnd(), snapshot(&[LASTING]), true)
        .await
        .expect("quote");
    let lasts = |id: &str| {
        let rate = quote.rate(id).expect(id);
        rate.expires_at - rate.quoted_at
    };
    assert_eq!(lasts("FakeLasting:forever"), 86_400);
    assert!(
        (3_590..=3_600).contains(&lasts("FakeLasting:hour")),
        "a shorter time is kept"
    );
    assert_eq!(lasts("FakeLasting:unsaid"), 1_800);
}

#[laravel::test(app = create)]
async fn an_address_picked_from_the_catalogue_carries_its_codes_and_is_quoted_again(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let typed = request(hanoi(), vec![goods(500, 1)]);
    let mut picked = typed.clone();
    picked.destination.codes.provider = "AddressVN".into();
    picked
        .destination
        .codes
        .components
        .insert("ward".into(), "00004".into());
    assert_ne!(request_hash(&typed), request_hash(&picked));
    let scope = QuoteScope::new("rates5");
    let first = quote_with(&scope, &typed, &vnd(), snapshot(&[FAST]), true)
        .await
        .expect("quote");
    let second = quote_with(&scope, &picked, &vnd(), snapshot(&[FAST]), true)
        .await
        .expect("quote");
    assert_ne!(
        first.rates[0].display_amount, second.rates[0].display_amount,
        "the carrier priced the coded address"
    );
}

#[laravel::test(app = create)]
async fn no_service_is_offered_when_shipping_is_off_for_the_store(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    set_config(OTHER_STORE, "use_shipping", "0").await;
    let mut other = request(hanoi(), vec![goods(500, 1)]);
    other.store_id = OTHER_STORE.into();
    let quote = quote_with(&QuoteScope::new("rates6"), &other, &vnd(), snapshot(&[FAST]), true)
        .await
        .expect("quote");
    assert!(quote.rates.is_empty() && quote.errors.is_empty());
}
