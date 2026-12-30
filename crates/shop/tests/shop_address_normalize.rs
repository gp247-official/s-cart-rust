//! Feature-Test: the server checks and normalises an address before it is written — official names replace what
//! was typed, codes are kept in `address_meta` beside the names, a ward of another province is refused when
//! matching is strict and accepted as typed when it is not, codes of the wrong shape are ignored, an edit that
//! leaves the address alone is not checked again, and nothing of `address_meta` is taken from the request.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-server-normalize
// @aidlc-story US-shop-address-structured-meta
// @aidlc-adr ADR-shop-address-capability-provider-contract

mod support;

use std::collections::BTreeMap;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_address::application::service::{apply_to, field_set};
use gp247_shop::shop_address::domain::field::Context;
use gp247_shop::shop_address::domain::resolution::{AddressData, AddressInput, AddressMeta, META_COLUMN};
use laravel::testing::prelude::*;
use support::address::{context, countries, create, set_config, show_fields};

fn input(pairs: &[(&str, &str)]) -> AddressInput {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn data(pairs: &[(&str, &str)]) -> AddressData {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), Some(v.to_string())))
        .collect()
}

async fn vietnam_form() -> (
    gp247_shop::shop_address::application::context::AddressContext,
    gp247_shop::shop_address::domain::field::AddressFieldSet,
) {
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;
    let context = context().await;
    let set = field_set(&context, Some("VN"), Context::Checkout)
        .await
        .expect("field set");
    (context, set)
}

#[laravel::test(app = create)]
async fn official_names_replace_what_was_typed_and_codes_go_to_address_meta(_app: Application) {
    assert_test_database().await;
    let (context, set) = vietnam_form().await;
    let sent = input(&[
        ("city", "x"),
        ("city_code", "01"),
        ("ward", "phường ba đình"),
        ("address_meta", "{\"forged\":1}"),
    ]);

    let written = apply_to(
        &context,
        &set,
        &sent,
        data(&[("city", "x"), ("ward", "phường ba đình")]),
        None,
    )
    .await
    .expect("accepted");

    assert_eq!(written["city"].as_deref(), Some("Thành phố Hà Nội"));
    assert_eq!(written["ward"].as_deref(), Some("Phường Ba Đình"));
    let meta = AddressMeta::from_json(written[META_COLUMN].as_deref().expect("meta")).expect("coded");
    assert_eq!(
        (
            meta.provider.as_str(),
            meta.country.as_str(),
            meta.data_version.as_str()
        ),
        ("FakeVN", "VN", "test-1")
    );
    assert_eq!(meta.components["province"].code, "01");
    assert_eq!(meta.components["ward"].code, "00004");
}

#[laravel::test(app = create)]
async fn a_ward_of_another_province_is_refused_when_matching_is_strict(_app: Application) {
    assert_test_database().await;
    let (context, set) = vietnam_form().await;
    let sent = input(&[("city", ""), ("city_code", "79"), ("ward", ""), ("ward_code", "00004")]);

    let refused = apply_to(&context, &set, &sent, AddressData::new(), None).await;
    let errors = refused.expect_err("refused");
    assert_eq!(errors.keys().collect::<Vec<_>>(), ["ward"]);

    let forged = input(&[("city_code", "99"), ("city", "")]);
    assert!(
        apply_to(&context, &set, &forged, AddressData::new(), None)
            .await
            .is_err(),
        "made-up code"
    );
}

#[laravel::test(app = create)]
async fn without_strict_matching_an_unmatched_address_is_kept_as_typed_without_codes(_app: Application) {
    assert_test_database().await;
    set_config("0", "address_mapping_VN", r#"{"provider":"FakeVN","strict":false,"fields":{"city":{"component":"province","editable":false},"ward":{"component":"ward","editable":false}}}"#).await;
    let (context, set) = vietnam_form().await;
    assert!(!set.strict);
    let sent = input(&[("city", "Atlantis"), ("ward", "Nowhere")]);

    let written = apply_to(
        &context,
        &set,
        &sent,
        data(&[("city", "Atlantis"), ("ward", "Nowhere")]),
        None,
    )
    .await
    .expect("accepted");
    assert_eq!(written["city"].as_deref(), Some("Atlantis"));
    assert_eq!(written[META_COLUMN], None);
}

#[laravel::test(app = create)]
async fn a_code_of_the_wrong_shape_is_ignored_and_the_name_decides(_app: Application) {
    assert_test_database().await;
    let (context, set) = vietnam_form().await;
    let sent = input(&[("city", "Thành phố Hồ Chí Minh"), ("city_code", "79' OR '1'='1")]);

    let written = apply_to(&context, &set, &sent, AddressData::new(), None)
        .await
        .expect("accepted");
    let meta = AddressMeta::from_json(written[META_COLUMN].as_deref().expect("meta")).expect("coded");
    assert_eq!(meta.components["province"].code, "79");
}

#[laravel::test(app = create)]
async fn an_edit_that_leaves_the_address_alone_is_not_checked_again(_app: Application) {
    assert_test_database().await;
    let (context, set) = vietnam_form().await;
    let current = BTreeMap::from([("city".to_string(), "Old typed city".to_string())]);
    let sent = input(&[("city", "Old typed city"), ("note", "call first")]);

    let written = apply_to(&context, &set, &sent, data(&[("note", "call first")]), Some(&current))
        .await
        .expect("untouched");
    assert!(!written.contains_key(META_COLUMN), "address_meta is left as stored");
}

#[laravel::test(app = create)]
async fn an_address_moved_to_a_country_without_provider_loses_its_codes(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("country", true)]).await;
    let context = context().await;
    let set = field_set(&context, Some("US"), Context::Checkout)
        .await
        .expect("field set");
    let sent = input(&[("country", "US"), ("city", "Springfield")]);

    let written = apply_to(&context, &set, &sent, data(&[("city", "Springfield")]), None)
        .await
        .expect("accepted");
    assert_eq!(written.get(META_COLUMN), Some(&None));
}

#[laravel::test(app = create)]
async fn a_country_change_without_new_codes_drops_the_old_codes(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;
    let context = context().await;
    let current = BTreeMap::from([
        ("country".to_string(), "VN".to_string()),
        ("city".to_string(), "Thành phố Hà Nội".to_string()),
    ]);

    let unserved = field_set(&context, Some("US"), Context::Checkout)
        .await
        .expect("fields");
    let written = apply_to(
        &context,
        &unserved,
        &input(&[("country", "US")]),
        AddressData::new(),
        Some(&current),
    )
    .await
    .expect("accepted");
    assert_eq!(
        written.get(META_COLUMN),
        Some(&None),
        "moved to a country without provider"
    );

    let served = field_set(&context, Some("JP"), Context::Checkout)
        .await
        .expect("fields");
    let written = apply_to(
        &context,
        &served,
        &input(&[("country", "JP")]),
        AddressData::new(),
        Some(&current),
    )
    .await
    .expect("accepted");
    assert_eq!(written.get(META_COLUMN), Some(&None), "moved to another served country");
}
