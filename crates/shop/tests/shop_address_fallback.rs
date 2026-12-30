//! Feature-Test: a failing address provider never blocks registration or an order — a schema failure turns the
//! whole block into free text, a failing, panicking or hanging list or lookup answers "fall back to typing", and a
//! failing check accepts the address as typed without codes even when matching is strict.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-free-text-fallback
// @aidlc-adr ADR-shop-address-provider-fault-isolation

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_address::application::service::{apply_to, field_set, lookup, options};
use gp247_shop::shop_address::domain::field::{Context, InputKind};
use gp247_shop::shop_address::domain::resolution::{AddressData, AddressInput, META_COLUMN};
use laravel::testing::prelude::*;
use support::address::{context, countries, create, show_fields};

fn input(pairs: &[(&str, &str)]) -> AddressInput {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

#[laravel::test(app = create)]
async fn a_provider_whose_schema_fails_leaves_the_form_as_free_text(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;
    let context = context().await;

    let set = field_set(&context, Some("TH"), Context::Checkout)
        .await
        .expect("field set");
    assert!(!set.has_provider());
    assert!(
        set.fields
            .iter()
            .all(|f| f.input == InputKind::Text && f.component.is_none())
    );
}

#[laravel::test(app = create)]
async fn failing_or_panicking_lists_and_lookups_fall_back_to_typing(_app: Application) {
    assert_test_database().await;
    let context = context().await;
    for country in ["KR", "SG"] {
        let listed = options(&context, country, "province", None).await;
        assert!(listed.fallback && listed.options.is_empty(), "{country}: options");
        let looked = lookup(&context, country, "10000").await;
        assert!(looked.fallback && looked.suggestions.is_empty(), "{country}: lookup");
    }
}

#[laravel::test(app = create)]
async fn a_provider_that_does_not_answer_in_time_falls_back_to_typing(_app: Application) {
    assert_test_database().await;
    let context = context().await;
    let started = std::time::Instant::now();
    let listed = options(&context, "MY", "province", None).await;
    assert!(listed.fallback);
    assert!(started.elapsed().as_secs() < 10, "the time limit cuts the call");
}

#[laravel::test(app = create)]
async fn a_failing_check_accepts_the_address_as_typed_even_when_matching_is_strict(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;
    let context = context().await;
    for country in ["KR", "SG"] {
        let set = field_set(&context, Some(country), Context::Checkout)
            .await
            .expect("field set");
        assert!(set.has_provider() && set.strict, "{country}");
        let sent = input(&[("country", country), ("city", "Typed city"), ("ward", "Typed ward")]);
        let written = apply_to(&context, &set, &sent, AddressData::new(), None)
            .await
            .expect("accepted as typed");
        assert_eq!(written.get(META_COLUMN), Some(&None), "{country}: no codes");
    }
}
