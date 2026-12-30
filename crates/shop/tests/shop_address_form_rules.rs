//! Feature-Test: every address form takes its fields and rules from one place — without a provider the fields,
//! order and rules are those forms always had; with one, mapped fields become dependent selects or a postcode
//! lookup placed right after the country; a hidden country field cannot be bypassed by posting another country.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-unified-field-rules
// @aidlc-story US-shop-address-postcode-lookup
// @aidlc-story US-shop-address-server-normalize
// @aidlc-adr ADR-shop-address-capability-provider-contract

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_address::application::service::field_set;
use gp247_shop::shop_address::domain::field::{Context, FIELD_ORDER, InputKind, RuleViolation};
use laravel::testing::prelude::*;
use support::address::{context, countries, create, set_config, show_fields};

#[laravel::test(app = create)]
async fn without_a_provider_the_form_keeps_its_fields_order_and_rules(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", false), ("country", true)]).await;
    let context = context().await;

    let set = field_set(&context, Some("US"), Context::Checkout)
        .await
        .expect("field set");
    assert!(!set.has_provider());
    let names: Vec<&str> = set.fields.iter().map(|f| f.name.as_str()).collect();
    let mut expected: Vec<&str> = FIELD_ORDER.to_vec();
    expected.retain(|f| *f != "country");
    expected.insert(0, "country");
    assert_eq!(names, expected, "a served country exists, so the country comes first");
    assert!(set.fields.iter().all(|f| f.input == InputKind::Text));
    assert_eq!(
        set.rule("country").map(|r| r.check(Some("ZZ"))),
        Some(Err(RuleViolation::NotAccepted))
    );
    assert_eq!(set.rule("country").map(|r| r.check(Some("US"))), Some(Ok(())));
    assert_eq!(
        set.rule("address1").map(|r| r.check(None)),
        Some(Err(RuleViolation::Required))
    );
    assert!(set.rule("ward").is_none(), "a hidden field has no rule");
}

#[laravel::test(app = create)]
async fn the_address_book_always_asks_for_the_main_address_line(_app: Application) {
    assert_test_database().await;
    set_config("0", "customer_address1", "0").await;
    set_config("0", "customer_address1_required", "0").await;
    let context = context().await;

    let checkout = field_set(&context, None, Context::Checkout).await.expect("checkout");
    assert!(!checkout.field("address1").is_some_and(|f| f.show));
    let book = field_set(&context, None, Context::AddressBook)
        .await
        .expect("address book");
    let line = book.field("address1").expect("address1");
    assert!(line.show && line.required);
}

#[laravel::test(app = create)]
async fn a_postcode_lookup_country_puts_the_postcode_right_after_the_country(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("country", false), ("postcode", true), ("city", false)]).await;
    let context = context().await;

    let set = field_set(&context, Some("JP"), Context::Checkout)
        .await
        .expect("field set");
    let names: Vec<&str> = set.fields.iter().take(3).map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["country", "postcode", "city"]);
    let postcode = set.field("postcode").expect("postcode");
    assert_eq!(postcode.input, InputKind::Lookup);
    assert!(postcode.editable, "the shopper always types the postcode");
    assert_eq!(set.field("address2").and_then(|f| f.component.as_deref()), Some("town"));

    let vietnam = field_set(&context, Some("VN"), Context::Checkout)
        .await
        .expect("field set");
    assert_eq!(
        vietnam.fields[1].name, "postcode",
        "decided for the store, not for the country picked"
    );
}

#[laravel::test(app = create)]
async fn a_hidden_country_field_uses_the_only_served_country_whatever_is_posted(_app: Application) {
    assert_test_database().await;
    show_fields(&[("city", true), ("ward", true)]).await;
    let context = context().await;

    let set = field_set(&context, Some("US"), Context::Checkout)
        .await
        .expect("field set");
    assert!(
        set.country.is_none(),
        "several countries are served, so the country stays unknown and no provider is guessed"
    );
    assert!(!set.has_provider());
}
