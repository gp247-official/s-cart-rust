//! Feature-Test: the Vietnamese administrative units bundled with S-Cart are the official list in force on
//! 2026-11-24 (34 provinces, 3,321 units), and a name matches the same unit as in the S-Cart PHP plugin — by code
//! first, then by name from strict to loose, refusing names that two units share without accents.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-bundled-vn-provider
// @aidlc-story US-shop-address-server-normalize
// @aidlc-adr ADR-shop-address-bundled-vn-catalog
// @aidlc-adr ADR-compat-foundation-cross-platform-test-vectors

use gp247_address_vn::catalog::{CATALOG_JSON, Catalog};
use serde::Deserialize;

const VECTORS: &str = include_str!("vectors/address-vn_match.json");

#[derive(Deserialize)]
struct File {
    catalog: Facts,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Facts {
    version: String,
    provinces: usize,
    units: usize,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    input: Input,
    expected: Expected,
}

#[derive(Deserialize)]
struct Input {
    find: String,
    province: Option<String>,
    code: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Expected {
    code: Option<String>,
}

#[test]
fn the_bundled_list_is_the_official_one_of_2026_11_24() {
    let catalog = Catalog::bundled().expect("bundled catalog");
    let file: File = serde_json::from_str(VECTORS).expect("vectors");
    assert_eq!(catalog.version(), "2026-11-24");
    assert_eq!(catalog.version(), file.catalog.version);
    assert_eq!(catalog.provinces().len(), 34);
    assert_eq!(catalog.provinces().len(), file.catalog.provinces);
    assert_eq!(catalog.unit_count(), 3321);
    assert_eq!(catalog.unit_count(), file.catalog.units);
    let source: serde_json::Value = serde_json::from_slice(CATALOG_JSON).expect("json");
    assert!(
        source["source"]
            .as_str()
            .is_some_and(|s| s.contains("danhmuchanhchinh.nso.gov.vn")),
        "the file names its source"
    );
}

#[test]
fn names_and_codes_match_the_same_units_as_the_php_plugin() {
    let catalog = Catalog::bundled().expect("bundled catalog");
    let file: File = serde_json::from_str(VECTORS).expect("vectors");
    assert!(file.cases.len() >= 90);
    for case in &file.cases {
        let input = &case.input;
        let found = match input.find.as_str() {
            "province" => catalog.find_province(input.code.as_deref(), input.name.as_deref()),
            _ => catalog.find_ward(
                input.province.as_deref().expect("province of a ward case"),
                input.code.as_deref(),
                input.name.as_deref(),
            ),
        };
        assert_eq!(
            found.map(|u| u.code.as_str()),
            case.expected.code.as_deref(),
            "{}",
            case.name
        );
    }
}

#[test]
fn every_unit_matches_itself_by_its_official_name() {
    let catalog = Catalog::bundled().expect("bundled catalog");
    for province in catalog.provinces() {
        assert_eq!(
            catalog.find_province(None, Some(&province.name)).map(|u| &u.code),
            Some(&province.code)
        );
        for ward in catalog.wards(&province.code) {
            assert_eq!(
                catalog
                    .find_ward(&province.code, None, Some(&ward.name))
                    .map(|u| &u.code),
                Some(&ward.code),
                "{}",
                ward.name
            );
            assert_eq!(
                catalog
                    .find_ward(&province.code, None, Some(&ward.name.to_uppercase()))
                    .map(|u| &u.code),
                Some(&ward.code),
                "{} in capitals",
                ward.name
            );
        }
    }
}
