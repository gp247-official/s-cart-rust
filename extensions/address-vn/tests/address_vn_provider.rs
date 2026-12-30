//! Feature-Test: the Vietnamese provider describes two levels (province, then ward under it), lists the wards of the
//! chosen province only, returns official names and codes for a submitted address and names the level that does
//! not match; it registers for the `AddressVN` extension so it serves only stores where AddressVN is on.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-bundled-vn-provider
// @aidlc-story US-shop-address-dependent-select
// @aidlc-story US-shop-address-provider-contract
// @aidlc-adr ADR-shop-address-bundled-vn-catalog

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use gp247_address_vn::provider::{VietnamAddressProvider, keys};
use gp247_address_vn::{CONFIG_KEY, MANIFEST, registered_provider};
use gp247_core::plugin_manager::application::capabilities::ProviderOwner;
use gp247_core::plugin_manager::domain::manifest::parse;
use gp247_core::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use gp247_shop::address::{AddressProvider, ComponentInput, ComponentKind};

/// The provider answers from memory: its futures are ready on the first poll.
fn now<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    match future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the provider answers from memory"),
    }
}

fn input(code: Option<&str>, name: Option<&str>) -> ComponentInput {
    ComponentInput {
        code: code.map(str::to_string),
        name: name.map(str::to_string),
    }
}

#[test]
fn the_schema_has_a_province_level_and_a_ward_level_under_it_mapped_to_city_and_ward() {
    let provider = VietnamAddressProvider::bundled();
    assert_eq!(provider.countries(), ["VN"]);
    let schema = now(provider.schema("VN")).expect("schema");
    assert_eq!(schema.data_version, "2026-11-24");
    let province = schema.component("province").expect("province");
    let ward = schema.component("ward").expect("ward");
    assert_eq!((province.kind, province.parent.as_deref()), (ComponentKind::List, None));
    assert_eq!(
        (ward.kind, ward.parent.as_deref()),
        (ComponentKind::List, Some("province"))
    );
    assert_eq!(schema.default_mapping.get("city").map(String::as_str), Some("province"));
    assert_eq!(schema.default_mapping.get("ward").map(String::as_str), Some("ward"));
    assert!(provider.options().is_some(), "it lists options");
    assert!(provider.postcode().is_none(), "it does not resolve postcodes");
}

#[test]
fn choosing_a_province_lists_only_its_wards() {
    let provider = VietnamAddressProvider::bundled();
    let lists = provider.options().expect("lists options");
    let provinces = now(lists.options("VN", "province", None, "vi")).expect("provinces");
    assert_eq!(provinces.len(), 34);
    assert_eq!(provinces[0].code, "01");
    let hanoi = now(lists.options("VN", "ward", Some("01"), "vi")).expect("wards");
    assert!(hanoi.iter().any(|w| w.name == "Phường Ba Đình"));
    let hcm = now(lists.options("VN", "ward", Some("79"), "vi")).expect("wards");
    assert!(
        hcm.iter().all(|w| !hanoi.contains(w)),
        "no ward of Hà Nội under Hồ Chí Minh"
    );
    assert!(
        now(lists.options("VN", "ward", None, "vi"))
            .expect("no parent")
            .is_empty()
    );
    assert!(
        now(lists.options("VN", "ward", Some("99"), "vi"))
            .expect("unknown")
            .is_empty()
    );
    assert!(
        now(lists.options("VN", "street", None, "vi"))
            .expect("unknown level")
            .is_empty()
    );
}

#[test]
fn a_submitted_address_comes_back_with_official_names_and_codes() {
    let provider = VietnamAddressProvider::bundled();
    let submitted = BTreeMap::from([
        ("province".to_string(), input(None, Some("ha noi"))),
        ("ward".to_string(), input(Some("00004"), Some("anything"))),
    ]);
    let normalized = now(provider.normalize("VN", &submitted, "vi")).expect("normalized");
    assert!(normalized.errors.is_empty());
    assert_eq!(normalized.components["province"].name, "Thành phố Hà Nội");
    assert_eq!(normalized.components["ward"].code, "00004");
    assert_eq!(normalized.components["ward"].name, "Phường Ba Đình");
}

#[test]
fn a_ward_of_another_province_or_an_unknown_province_is_named_as_wrong() {
    let provider = VietnamAddressProvider::bundled();
    let wrong_ward = BTreeMap::from([
        ("province".to_string(), input(Some("79"), None)),
        ("ward".to_string(), input(Some("00004"), None)),
    ]);
    let normalized = now(provider.normalize("VN", &wrong_ward, "vi")).expect("normalized");
    assert!(normalized.has("province"));
    assert_eq!(
        normalized.errors.get("ward").map(String::as_str),
        Some(keys::UNKNOWN_WARD)
    );
    let unknown = BTreeMap::from([
        ("province".to_string(), input(None, Some("Atlantis"))),
        ("ward".to_string(), input(None, Some("Phường Ba Đình"))),
    ]);
    let normalized = now(provider.normalize("VN", &unknown, "vi")).expect("normalized");
    assert_eq!(
        normalized.errors.get("province").map(String::as_str),
        Some(keys::UNKNOWN_PROVINCE)
    );
    assert!(normalized.errors.contains_key("ward"));
    assert!(normalized.components.is_empty());
}

#[test]
fn the_provider_belongs_to_the_address_vn_extension_and_ships_its_labels() {
    let registered = registered_provider();
    assert_eq!(registered.id, CONFIG_KEY);
    assert_eq!(registered.spec_version, 1);
    assert_eq!(
        registered.owner,
        ProviderOwner::Extension {
            group: ExtensionGroup::Plugins,
            key: "AddressVN".to_string()
        }
    );
    let labels = registered.provider.translations();
    for locale in ["vi", "en", "ja"] {
        for key in [keys::PROVINCE, keys::WARD, keys::UNKNOWN_PROVINCE, keys::UNKNOWN_WARD] {
            assert!(
                labels
                    .iter()
                    .any(|t| t.key == key && t.locale == locale && !t.text.is_empty()),
                "{key} in {locale}"
            );
        }
    }
}

#[test]
fn the_manifest_declares_a_bundled_plugin_with_the_address_capability() {
    let parsed = parse(MANIFEST).expect("valid manifest");
    let manifest = parsed.manifest;
    assert_eq!(manifest.key, CONFIG_KEY);
    assert_eq!(manifest.tier, Tier::Bundled);
    assert_eq!(manifest.group, ExtensionGroup::Plugins);
    assert_eq!(manifest.version.to_string(), gp247_address_vn::VERSION);
    assert!(
        manifest
            .capabilities
            .iter()
            .any(|c| c.name == "address" && c.version == 1)
    );
}
