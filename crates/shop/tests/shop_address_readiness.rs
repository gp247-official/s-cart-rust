//! Feature-Test: the address mapping says what is still missing for the form to work — a mapped field switched
//! off, a child level mapped without its parent, a hidden country while several countries are served, a template with
//! its own address pages — and lists the checks that pass too.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-readiness-check
// @aidlc-story US-TPL-address-block-contract

mod support;

use gp247_core::kernel::locale::Locale;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_address::application::context::AddressContext;
use gp247_shop::shop_address::application::settings::readiness;
use gp247_shop::shop_address::domain::readiness::{CheckState, Fix};
use laravel::testing::prelude::*;
use support::address::{
    OTHER_STORE, context, create, install_template, set_config, show_fields, storefront_create, use_template,
};

#[laravel::test(app = create)]
async fn a_mapped_field_switched_off_is_an_error_with_a_way_to_fix_it(_app: Application) {
    assert_test_database().await;
    show_fields(&[("city", true)]).await;

    let checks = readiness(&context().await, "VN").await;
    let fields = checks.iter().find(|c| c.key == "fields_on").expect("fields check");
    assert_eq!(fields.state, CheckState::Error);
    assert_eq!(fields.fields, ["ward"]);
    assert_eq!(fields.fix, Some(Fix::CustomerFields));
    let country = checks
        .iter()
        .find(|c| c.key == "country_hidden")
        .expect("country check");
    assert_eq!(country.state, CheckState::Warning, "several countries are served");
}

#[laravel::test(app = create)]
async fn every_check_that_passes_is_listed_as_passed(_app: Application) {
    assert_test_database().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;

    let checks = readiness(&context().await, "VN").await;
    let states: Vec<(&str, CheckState)> = checks.iter().map(|c| (c.key, c.state)).collect();
    assert_eq!(states, [("fields_on", CheckState::Ok), ("parents", CheckState::Ok)]);
}

#[laravel::test(app = create)]
async fn a_child_level_mapped_without_its_parent_is_an_error(_app: Application) {
    assert_test_database().await;
    show_fields(&[("ward", true), ("country", true)]).await;
    set_config(
        "0",
        "address_mapping_VN",
        r#"{"provider":"FakeVN","fields":{"ward":{"component":"ward"}}}"#,
    )
    .await;

    let checks = readiness(&context().await, "VN").await;
    let parents = checks.iter().find(|c| c.key == "parents").expect("parents check");
    assert_eq!(parents.state, CheckState::Error);
}

#[laravel::test(app = create)]
async fn a_country_without_provider_only_says_so(_app: Application) {
    assert_test_database().await;
    let checks = readiness(&context().await, "US").await;
    assert_eq!(checks.len(), 1);
    assert_eq!((checks[0].key, checks[0].state), ("provider", CheckState::Warning));
}

/// Pages the readiness check names for `store`, in the order of the check.
async fn outdated_pages(store: &StoreId) -> Vec<String> {
    let context = AddressContext::load(store, Locale::parse("en").expect("locale"))
        .await
        .expect("context");
    readiness(&context, "VN")
        .await
        .into_iter()
        .find(|check| check.key == "template")
        .map(|check| {
            assert_eq!(check.state, CheckState::Warning);
            check.fields
        })
        .unwrap_or_default()
}

/// A template with its own copy of an address page that does not use the shared address block is reported, page by
/// page; a copy that uses the block, and pages the template does not have, are not. The settings of every store
/// (GLOBAL) are checked against the template of the root store.
#[laravel::test(app = storefront_create)]
async fn a_template_with_its_own_address_pages_is_reported(_app: Application) {
    assert_test_database().await;
    let typed = r#"<form><input name="city"></form>"#;
    let shared = r#"{% from "common/shop_address_fields.html" import shop_address_fields %}{{ shop_address_fields(address_block) }}"#;
    assert!(
        outdated_pages(&StoreId::root()).await.is_empty(),
        "a store on the platform pages"
    );
    install_template(
        "OldForms",
        &[
            ("auth/register.html", typed),
            ("screen/shop_checkout.html", typed),
            ("account/change_infomation.html", shared),
        ],
    )
    .await;
    install_template("NewForms", &[("auth/register.html", shared)]).await;
    use_template("1", "OldForms").await;
    use_template(OTHER_STORE, "NewForms").await;

    let outdated = ["auth/register.html", "screen/shop_checkout.html"];
    assert_eq!(outdated_pages(&StoreId::root()).await, outdated);
    assert_eq!(outdated_pages(&StoreId::global()).await, outdated);
    let other = StoreId::parse(OTHER_STORE).expect("store id");
    assert!(outdated_pages(&other).await.is_empty());
}
