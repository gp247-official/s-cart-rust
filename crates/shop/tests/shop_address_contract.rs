//! Feature-Test: address providers plug in through the address capability without any change to the shop — a
//! provider serves its country only where its extension runs, a mapping chooses between two providers of one
//! country (else the smallest key), and a provider of an unsupported contract version is refused.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-provider-contract
// @aidlc-story US-shop-address-bundled-vn-provider
// @aidlc-adr ADR-shop-address-capability-provider-contract

mod support;

use std::sync::Arc;

use gp247_core::plugin_manager::application::capabilities::{
    CapabilityError, CapabilityRegistry, ProviderOwner, RegisteredProvider,
};
use gp247_core::testing::assert_test_database;
use gp247_shop::address::AddressCapability;
use gp247_shop::shop_address::application::service::{field_set, provider_for};
use gp247_shop::shop_address::domain::field::{Context, InputKind};
use laravel::testing::prelude::*;
use support::address::{
    EXTENSION_PROVIDER, OTHER_STORE, context, context_with_extension, countries, create, set_config, show_fields,
};

#[laravel::test(app = create)]
async fn a_second_provider_serves_its_country_through_the_capability_without_changing_the_shop(_app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;
    let context = context().await;

    let served = context.served();
    assert!(served.contains(&"VN".to_string()) && served.contains(&"JP".to_string()));
    assert!(
        !served.contains(&"LA".to_string()),
        "an extension that is not running serves nothing"
    );

    let set = field_set(&context, Some("VN"), Context::Checkout)
        .await
        .expect("field set");
    assert_eq!(set.provider.as_deref(), Some("FakeVN"));
    assert_eq!(
        set.fields[0].name, "country",
        "the country comes first when a provider serves it"
    );
    assert_eq!(set.field("city").map(|f| f.input), Some(InputKind::Select));
    let ward = set.field("ward").expect("ward");
    assert_eq!(
        (ward.input, ward.parent_field.as_deref()),
        (InputKind::Select, Some("city"))
    );
}

#[laravel::test(app = create)]
async fn a_provider_runs_only_for_stores_where_its_extension_is_switched_on(_app: Application) {
    assert_test_database().await;

    let on = context_with_extension("1", true).await;
    assert_eq!(
        provider_for(&on, "LA").await.map(|p| p.entry.id),
        Some(EXTENSION_PROVIDER.to_string())
    );
    let store_off = context_with_extension(OTHER_STORE, true).await;
    assert!(
        provider_for(&store_off, "LA").await.is_none(),
        "switched off for store 2"
    );
    let absent = context_with_extension("1", false).await;
    assert!(provider_for(&absent, "LA").await.is_none(), "extension not running");
}

#[laravel::test(app = create)]
async fn the_mapping_chooses_between_two_providers_of_one_country_else_the_smallest_key(_app: Application) {
    assert_test_database().await;

    let chosen = provider_for(&context().await, "CN").await.expect("provider");
    assert_eq!(chosen.entry.id, "AlphaCN");

    set_config(
        "0",
        "address_mapping_CN",
        r#"{"provider":"ZetaCN","strict":true,"fields":{"city":{"component":"province","editable":false}}}"#,
    )
    .await;
    let chosen = provider_for(&context().await, "CN").await.expect("provider");
    assert_eq!(chosen.entry.id, "ZetaCN");
    assert!(chosen.mapping.stored);
}

#[laravel::test(app = create)]
async fn a_provider_of_an_unsupported_contract_version_is_refused(_app: Application) {
    let mut registry = CapabilityRegistry::<AddressCapability>::default();
    let provider = context().await.running()[0].provider.clone();
    let outdated = RegisteredProvider {
        id: "Old".to_string(),
        owner: ProviderOwner::Core,
        spec_version: 3,
        order: 0,
        provider: Arc::clone(&provider),
    };
    assert!(matches!(
        registry.register(outdated),
        Err(CapabilityError::UnsupportedVersion { .. })
    ));
    let current = RegisteredProvider {
        id: "Current".to_string(),
        owner: ProviderOwner::Core,
        spec_version: 1,
        order: 0,
        provider,
    };
    assert!(registry.register(current).is_ok());
}
