//! Feature-Test: the storefront address block (`common/shop_address_fields.html`) prints the fields of the form in their order —
//! list fields as comboboxes with the province list printed server-side (the form works without JavaScript), the
//! codes of the stored address, typed text escaped — and, for a country without provider, plain typed fields only.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-dependent-select
// @aidlc-story US-TPL-address-block-contract
// @aidlc-story US-shop-address-free-text-fallback
// @aidlc-story US-shop-address-structured-meta
// @aidlc-adr ADR-shop-address-form-block-react-jinja

mod support;

use std::collections::BTreeMap;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_address::application::service::field_set;
use gp247_shop::shop_address::domain::field::Context;
use gp247_shop::shop_address::domain::resolution::AddressMeta;
use gp247_shop::shop_address::infrastructure::block::{BlockInput, build};
use laravel::testing::prelude::*;
use laravel::view::{data, view};
use support::address::{context, countries, create, show_fields};

async fn rendered(country: &str, values: &[(&str, &str)], meta: Option<&str>) -> String {
    let context = context().await;
    let set = field_set(&context, Some(country), Context::Checkout)
        .await
        .expect("fields");
    let values: BTreeMap<String, String> = values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let meta = meta.and_then(AddressMeta::from_json);
    let block = build(
        &context,
        &BlockInput {
            set: &set,
            values: &values,
            meta: meta.as_ref(),
            errors: &BTreeMap::new(),
            area: "checkout",
        },
    )
    .await
    .expect("block data");
    view("shop_base::shop_address_fields", data! { address_block => block })
        .render()
        .expect("block renders")
        .into_string()
}

#[laravel::test(app = create)]
async fn a_served_country_gets_comboboxes_a_server_printed_province_list_and_the_stored_codes(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;

    let html = rendered(
        "VN",
        &[("city", "Thành phố Hà Nội"), ("ward", "Phường Ba Đình")],
        Some(r#"{"provider":"FakeVN","country":"VN","data_version":"test-1","components":{"province":{"code":"01","name":"x"},"ward":{"code":"00004","name":"y"}}}"#),
    )
    .await;

    assert!(html.contains(r#"data-testid="checkout-address-city""#), "{html}");
    assert!(html.contains(r#"data-gp247-address-input="select""#));
    assert!(
        html.contains(r#"<option value="Thành phố Hồ Chí Minh">"#),
        "root list printed"
    );
    assert!(html.contains(r#"name="city_code" value="01""#));
    assert!(html.contains(r#"name="ward_code" value="00004""#));
    assert!(html.contains("/vendor/shop/address.js"));
    let country = html.find("checkout-address-country").expect("country");
    let city = html.find("checkout-address-city").expect("city");
    assert!(country < city, "the country comes first");
}

#[laravel::test(app = create)]
async fn codes_of_another_provider_are_not_reused_and_typed_text_is_escaped(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;

    let html = rendered(
        "VN",
        &[("city", "<script>alert(1)</script>")],
        Some(r#"{"provider":"Other","components":{"province":{"code":"01"}}}"#),
    )
    .await;

    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains(r#"name="city_code" value="""#));
}

#[laravel::test(app = create)]
async fn a_country_without_provider_gets_plain_typed_fields(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("country", true)]).await;

    let html = rendered("US", &[("city", "Springfield")], None).await;

    assert!(!html.contains(r#"data-gp247-address-input="select""#));
    assert!(!html.contains("_code"));
    assert!(html.contains(r#"value="Springfield""#));
}

#[laravel::test(app = create)]
async fn codes_stored_for_another_country_are_not_reused(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;

    let html = rendered(
        "VN",
        &[("city", "Thành phố Hà Nội")],
        Some(r#"{"provider":"FakeVN","country":"LA","components":{"province":{"code":"01"}}}"#),
    )
    .await;

    assert!(html.contains(r#"name="city_code" value="""#), "{html}");
}

#[laravel::test(app = create)]
async fn the_country_is_picked_among_the_shop_countries_and_unmatched_values_are_flagged(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;

    let html = rendered("VN", &[("country", "VN"), ("city", "Hà Nội cũ")], None).await;

    assert!(
        html.contains(r#"<select id="checkout-address-country" name="country""#),
        "{html}"
    );
    assert!(html.contains(r#"<option value="VN" selected>Vietnam</option>"#));
    assert!(
        html.contains(r#"data-testid="checkout-address-city-unmatched""#),
        "a name without code is flagged"
    );
    assert!(
        !html.contains("checkout-address-ward-unmatched"),
        "an empty field is not flagged"
    );
}
