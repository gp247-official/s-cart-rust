//! Feature-Test: a carrier joins the shop with a plugin only — the shop quotes every carrier running for the store,
//! offers only the actions a carrier implements, and leaves out a carrier that fails or panics while the others still
//! quote.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

mod support;

use std::sync::Arc;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::ActiveSnapshot;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_shipping::application::providers::{ShippingProviders, capabilities};
use gp247_shop::shop_shipping::application::rate_service::{QuoteScope, UNAVAILABLE, quote_with};
use laravel::testing::prelude::*;
use support::shipping::{
    BROKEN, FAST, FLAT, OTHER_STORE, PANIC, create, extension, goods, hanoi, request, shipping_on, snapshot, vnd,
};

#[laravel::test(app = create)]
async fn carriers_added_by_plugins_are_quoted_without_changing_the_shop(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(
        &QuoteScope::new("contract1"),
        &ask,
        &vnd(),
        snapshot(&[FAST, FLAT]),
        true,
    )
    .await
    .expect("quote");
    let carriers: Vec<&str> = quote.rates.iter().map(|r| r.plugin_key.as_str()).collect();
    assert!(carriers.contains(&FAST) && carriers.contains(&FLAT), "{carriers:?}");
}

#[laravel::test(app = create)]
async fn a_carrier_switched_off_for_the_store_is_not_quoted_there(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let running = Arc::new(ActiveSnapshot::new(vec![
        extension(FAST, None),
        extension(FLAT, Some(OTHER_STORE)),
    ]));
    let mut other = request(hanoi(), vec![goods(500, 1)]);
    other.store_id = OTHER_STORE.into();
    let quote = quote_with(&QuoteScope::new("contract2"), &other, &vnd(), running, true)
        .await
        .expect("quote");
    assert!(!quote.rates.is_empty());
    assert!(quote.rates.iter().all(|r| r.plugin_key == FAST), "{:?}", quote.rates);
}

#[laravel::test(app = create)]
async fn a_carrier_that_only_quotes_offers_no_shipment_actions(_app: Application) {
    assert_test_database().await;
    let providers = laravel::resolve::<ShippingProviders>().await.expect("providers");
    let running = snapshot(&[FAST, FLAT]);
    let flat = providers.find(&StoreId::root(), &running, FLAT).expect("flat runs");
    let fast = providers.find(&StoreId::root(), &running, FAST).expect("fast runs");
    let only_quotes = capabilities(&flat, &running);
    assert!(!only_quotes.shipments && !only_quotes.cancel && !only_quotes.documents && !only_quotes.tracking);
    let all = capabilities(&fast, &running);
    assert!(all.shipments && all.cancel && all.documents && all.tracking && all.webhook && all.cod);
}

#[laravel::test(app = create)]
async fn a_failing_or_panicking_carrier_is_left_out_and_the_others_still_quote(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let ask = request(hanoi(), vec![goods(500, 1)]);
    let quote = quote_with(
        &QuoteScope::new("contract4"),
        &ask,
        &vnd(),
        snapshot(&[FAST, BROKEN, PANIC]),
        true,
    )
    .await
    .expect("a failing carrier never fails the quote");
    assert_eq!(quote.rates.len(), 2);
    assert!(quote.rates.iter().all(|r| r.plugin_key == FAST));
    for carrier in [BROKEN, PANIC] {
        assert_eq!(quote.errors[carrier][0].code, UNAVAILABLE, "{carrier}");
    }
}
