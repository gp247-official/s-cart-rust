//! Runs the shared PHP ↔ Rust vectors of `AddressForm` (`tests/vectors/shop-address_form-resolve.json`, copied
//! from the S-Cart PHP `design-artifacts/test-vectors/`) against [`super::form`].
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-unified-field-rules
// @aidlc-adr ADR-compat-foundation-cross-platform-test-vectors

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use super::field::{Context, InputKind, RuleKind};
use super::form::{FormInput, ServedProvider, effective_country, resolve};
use super::mapping::{EffectiveMapping, MappingRow};
use super::switches::switches;
use crate::shop_address::contract::AddressSchema;

const VECTORS: &str = include_str!("../../../tests/vectors/shop-address_form-resolve.json");

#[derive(Deserialize)]
struct File {
    schemas: BTreeMap<String, AddressSchema>,
    cases: Vec<Case>,
    country_cases: Vec<CountryCase>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    input: CaseInput,
    expected: Expected,
}

#[derive(Deserialize)]
struct CaseInput {
    context: String,
    country: Option<String>,
    switches: BTreeMap<String, String>,
    served: Vec<String>,
    provider: Option<ProviderInput>,
    postcode_first: bool,
    country_codes: Vec<String>,
}

#[derive(Deserialize)]
struct ProviderInput {
    id: String,
    schema: String,
    lists: bool,
    lookups: bool,
    mapping: BTreeMap<String, (String, bool)>,
    strict: bool,
}

#[derive(Deserialize)]
struct Expected {
    order: Vec<String>,
    fields: BTreeMap<String, Value>,
    rules: BTreeMap<String, (bool, String)>,
    provider: Option<String>,
    strict: bool,
}

#[derive(Deserialize)]
struct CountryCase {
    name: String,
    input: CountryInput,
    expected: Option<String>,
}

#[derive(Deserialize)]
struct CountryInput {
    requested: String,
    shown: bool,
    served: Vec<String>,
}

fn rule_name(kind: &RuleKind) -> &'static str {
    match kind {
        RuleKind::Text { .. } => "text",
        RuleKind::Postcode { .. } => "postcode",
        RuleKind::Country { .. } => "country",
    }
}

fn input_name(kind: InputKind) -> &'static str {
    match kind {
        InputKind::Text => "text",
        InputKind::Select => "select",
        InputKind::Lookup => "lookup",
    }
}

#[test]
fn form_resolution_matches_the_shared_php_vectors() {
    let file: File = serde_json::from_str(VECTORS).expect("vector file");
    assert!(!file.cases.is_empty());
    for case in &file.cases {
        let context = Context::parse(&case.input.context).expect("known context");
        let stored = &case.input.switches;
        let switches = switches(|key| stored.get(key).cloned(), context);
        let mapping = case.input.provider.as_ref().map(|p| EffectiveMapping {
            provider: p.id.clone(),
            strict: p.strict,
            fields: p
                .mapping
                .iter()
                .map(|(f, (c, e))| {
                    (
                        f.clone(),
                        MappingRow {
                            component: c.clone(),
                            editable: *e,
                        },
                    )
                })
                .collect(),
            stored: true,
        });
        let provider = case
            .input
            .provider
            .as_ref()
            .zip(mapping.as_ref())
            .map(|(p, m)| ServedProvider {
                id: &p.id,
                schema: &file.schemas[&p.schema],
                lists: p.lists,
                lookups: p.lookups,
                mapping: m,
            });
        let set = resolve(
            &FormInput {
                store_id: "1",
                context,
                country: case.input.country.as_deref(),
                switches: &switches,
                served: &case.input.served,
                provider,
                postcode_first: case.input.postcode_first,
                country_codes: &case.input.country_codes,
            },
            |name, _| name.to_string(),
        );
        let name = &case.name;
        let order: Vec<&str> = set.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(order, case.expected.order, "{name}: order");
        assert_eq!(set.provider, case.expected.provider, "{name}: provider");
        assert_eq!(set.strict, case.expected.strict, "{name}: strict");
        for field in &set.fields {
            let actual = serde_json::json!({
                "show": field.show,
                "required": field.required,
                "input": input_name(field.input),
                "component": field.component,
                "parent_field": field.parent_field,
                "editable": field.editable,
            });
            match case.expected.fields.get(&field.name) {
                Some(expected) => assert_eq!(&actual, expected, "{name}: field {}", field.name),
                None => {
                    assert_eq!(actual["input"], "text", "{name}: {} is free text", field.name);
                    assert!(field.component.is_none() && field.editable, "{name}: {}", field.name);
                }
            }
        }
        let rules: BTreeMap<String, (bool, String)> = set
            .rules
            .iter()
            .map(|(f, r)| (f.clone(), (r.required, rule_name(&r.kind).to_string())))
            .collect();
        assert_eq!(rules, case.expected.rules, "{name}: rules");
    }
    for case in &file.country_cases {
        let actual = effective_country(Some(&case.input.requested), case.input.shown, &case.input.served);
        assert_eq!(actual, case.expected, "{}", case.name);
    }
}
