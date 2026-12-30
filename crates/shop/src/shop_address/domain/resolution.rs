//! Turning a submitted address into what is stored: codes and names filtered before they reach the provider, the
//! provider's verdict turned into official names, per-field errors and the `address_meta` value (S-Cart PHP
//! `AddressService::resolution`, `AddressMeta`, `AddressResolution`). The server decides; nothing of `address_meta`
//! comes from the request.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-server-normalize
// @aidlc-story US-shop-address-structured-meta
// @aidlc-adr ADR-shop-address-capability-provider-contract

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::field::{AddressField, AddressFieldSet, CODE_MAX, InputKind, MAPPABLE_FIELDS, NAME_MAX};
use crate::shop_address::contract::{
    AddressSchema, ComponentInput, ComponentKind, MatchedComponent, NormalizedAddress,
};

/// A submitted address: field => value, plus `<field>_code` => code.
pub type AddressInput = BTreeMap<String, String>;

/// Column values about to be written (`None` = NULL), including `address_meta`.
pub type AddressData = BTreeMap<String, Option<String>>;

/// Column holding the codes.
pub const META_COLUMN: &str = "address_meta";

/// `raw` as a component code, when it has the shape of one (letters, digits, `_`, `.`, `-`; at most 64).
///
/// AI-DLC: unit shop-address · story US-shop-address-server-normalize
pub fn clean_code(raw: &str) -> Option<String> {
    let code = raw.trim();
    let valid = !code.is_empty()
        && code.len() <= CODE_MAX
        && code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    valid.then(|| code.to_string())
}

/// `raw` trimmed and cut to the column size; `None` when empty.
///
/// AI-DLC: unit shop-address · story US-shop-address-server-normalize
pub fn clean_name(raw: &str) -> Option<String> {
    let name: String = raw.trim().chars().take(NAME_MAX).collect();
    let name = name.trim_end().to_string();
    (!name.is_empty()).then_some(name)
}

/// What the form sent for each mapped field, keyed by component; a code of the wrong shape is dropped (the name
/// decides) and fields sent empty are skipped.
///
/// AI-DLC: unit shop-address · story US-shop-address-server-normalize
pub fn submitted_components(set: &AddressFieldSet, input: &AddressInput) -> BTreeMap<String, ComponentInput> {
    set.mapped()
        .filter_map(|field| {
            let code = input.get(&format!("{}_code", field.name)).and_then(|c| clean_code(c));
            let name = input.get(&field.name).and_then(|n| clean_name(n));
            if code.is_none() && name.is_none() {
                return None;
            }
            Some((field.component.clone()?, ComponentInput { code, name }))
        })
        .collect()
}

/// The codes stored with an address.
///
/// AI-DLC: unit shop-address · story US-shop-address-structured-meta
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressMeta {
    /// Provider id.
    pub provider: String,
    /// Country.
    pub country: String,
    /// Provider data version.
    pub data_version: String,
    /// Component key => code and official name.
    pub components: BTreeMap<String, MatchedComponent>,
}

impl AddressMeta {
    /// JSON text stored in the column.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Reads a stored value; anything without at least one coded component is `None`.
    pub fn from_json(raw: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Loose {
            #[serde(default)]
            provider: Option<String>,
            #[serde(default)]
            country: Option<String>,
            #[serde(default)]
            data_version: Option<String>,
            #[serde(default)]
            components: BTreeMap<String, serde_json::Value>,
        }
        let loose: Loose = serde_json::from_str(raw).ok()?;
        let components: BTreeMap<String, MatchedComponent> = loose
            .components
            .into_iter()
            .filter_map(|(key, value)| {
                let code = value.get("code")?.as_str()?.to_string();
                let name = value
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or_default()
                    .to_string();
                Some((key, MatchedComponent { code, name }))
            })
            .collect();
        (!components.is_empty()).then(|| Self {
            provider: loose.provider.unwrap_or_default(),
            country: loose.country.unwrap_or_default(),
            data_version: loose.data_version.unwrap_or_default(),
            components,
        })
    }
}

/// Outcome of checking one address.
///
/// AI-DLC: unit shop-address · story US-shop-address-server-normalize
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AddressResolution {
    /// Field => official name to store.
    pub values: BTreeMap<String, String>,
    /// Codes to store (`None` when nothing matched).
    pub meta: Option<AddressMeta>,
    /// Field => message; non-empty means the address is refused.
    pub errors: BTreeMap<String, String>,
}

impl AddressResolution {
    /// Whether the address may be stored.
    pub fn passes(&self) -> bool {
        self.errors.is_empty()
    }

    /// `data` with official names and `address_meta` applied.
    pub fn apply_to(&self, mut data: AddressData) -> AddressData {
        for (field, value) in &self.values {
            data.insert(field.clone(), Some(value.clone()));
        }
        data.insert(META_COLUMN.to_string(), self.meta.as_ref().map(AddressMeta::to_json));
        data
    }
}

/// Texts the verdict needs, rendered by the caller.
///
/// AI-DLC: unit shop-address · story US-shop-address-server-normalize
pub struct Texts<'a> {
    /// "Choose a value from the list" for `field`.
    pub not_in_list: &'a dyn Fn(&AddressField) -> String,
    /// The provider's message `key` for `field` (falls back to `not_in_list` when untranslated).
    pub provider_message: &'a dyn Fn(&str, &AddressField) -> String,
    /// Cleans a name returned by the provider before it is stored.
    pub clean: &'a dyn Fn(&str) -> String,
}

/// The verdict on `submitted` given the provider's answer.
///
/// AI-DLC: unit shop-address · story US-shop-address-server-normalize
pub fn resolve(
    set: &AddressFieldSet,
    schema: &AddressSchema,
    input: &AddressInput,
    submitted: &BTreeMap<String, ComponentInput>,
    normalized: &NormalizedAddress,
    texts: &Texts<'_>,
) -> AddressResolution {
    let mut values = BTreeMap::new();
    let mut components = BTreeMap::new();
    let mut errors = BTreeMap::new();
    for field in set.mapped() {
        let Some(key) = field.component.as_deref().filter(|k| submitted.contains_key(*k)) else {
            continue;
        };
        let kind = schema.component(key).map(|c| c.kind);
        let Some(found) = normalized.components.get(key) else {
            // WHY select only: without a list to pick from the shopper could only guess the exact name.
            if set.strict && kind == Some(ComponentKind::List) && field.input == InputKind::Select {
                errors.insert(field.name.clone(), (texts.not_in_list)(field));
            } else if set.strict
                && kind == Some(ComponentKind::Lookup)
                && let Some(reason) = normalized.errors.get(key)
            {
                // WHY only with a reason: a postcode merely unknown may be newer than the provider's data.
                errors.insert(field.name.clone(), (texts.provider_message)(reason, field));
            }
            continue;
        };
        let matched = MatchedComponent {
            code: (texts.clean)(&found.code),
            name: (texts.clean)(&found.name),
        };
        if kind == Some(ComponentKind::Derived) && field.editable {
            // WHY: the shopper may extend a prefilled line; the code stays while the line starts with the match.
            let typed = input.get(&field.name).map(|v| v.trim()).unwrap_or_default();
            if !matched.name.is_empty() && typed.starts_with(&matched.name) {
                components.insert(key.to_string(), matched);
            }
            continue;
        }
        values.insert(field.name.clone(), matched.name.clone());
        components.insert(key.to_string(), matched);
    }
    if !errors.is_empty() {
        return AddressResolution {
            errors,
            ..AddressResolution::default()
        };
    }
    let meta = (!components.is_empty()).then(|| AddressMeta {
        provider: set.provider.clone().unwrap_or_default(),
        country: set.country.clone().unwrap_or_default(),
        data_version: set.data_version.clone(),
        components,
    });
    AddressResolution { values, meta, errors }
}

/// Whether the submitted address block differs from `current` (a code sent, or a field changed).
///
/// AI-DLC: unit shop-address · story US-shop-address-structured-meta
pub fn address_changed(input: &AddressInput, current: &BTreeMap<String, String>) -> bool {
    MAPPABLE_FIELDS.into_iter().chain(["country"]).any(|field| {
        let code_sent = input
            .get(&format!("{field}_code"))
            .is_some_and(|c| !c.trim().is_empty());
        let changed = input
            .get(field)
            .is_some_and(|v| v.trim() != current.get(field).map(|c| c.trim()).unwrap_or_default());
        code_sent || changed
    })
}

/// Whether the form sent any address field.
pub fn sent_address_field(input: &AddressInput) -> bool {
    MAPPABLE_FIELDS.into_iter().any(|f| input.contains_key(f))
}

/// Whether the form sent a field (or code) that a provider component feeds.
pub fn sent_mapped_field(set: &AddressFieldSet, input: &AddressInput) -> bool {
    set.mapped()
        .any(|f| input.contains_key(&f.name) || input.contains_key(&format!("{}_code", f.name)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shop_address::contract::AddressComponent;
    use crate::shop_address::domain::field::Context;

    fn field(name: &str, component: &str, input: InputKind, editable: bool) -> AddressField {
        AddressField {
            name: name.into(),
            show: true,
            required: false,
            label: name.into(),
            input,
            component: Some(component.into()),
            parent_field: None,
            editable,
            order: 0,
        }
    }

    fn set(strict: bool) -> AddressFieldSet {
        AddressFieldSet {
            store_id: "1".into(),
            country: Some("VN".into()),
            context: Context::Checkout,
            provider: Some("AddressVN".into()),
            strict,
            data_version: "2026-11-24".into(),
            fields: vec![
                field("city", "province", InputKind::Select, false),
                field("ward", "ward", InputKind::Text, false),
                field("postcode", "zip", InputKind::Lookup, true),
                field("address2", "town", InputKind::Text, true),
            ],
            rules: BTreeMap::new(),
        }
    }

    fn schema() -> AddressSchema {
        AddressSchema {
            country: "VN".into(),
            data_version: "2026-11-24".into(),
            components: vec![
                AddressComponent::new("province", "p", ComponentKind::List),
                AddressComponent::new("ward", "w", ComponentKind::List).under("province"),
                AddressComponent::new("zip", "z", ComponentKind::Lookup),
                AddressComponent::new("town", "t", ComponentKind::Derived),
            ],
            default_mapping: BTreeMap::new(),
            default_editable: Vec::new(),
        }
    }

    fn input(pairs: &[(&str, &str)]) -> AddressInput {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn texts_run(set: &AddressFieldSet, sent: &AddressInput, normalized: &NormalizedAddress) -> AddressResolution {
        let not_in_list = |f: &AddressField| format!("not-in-list:{}", f.name);
        let provider_message = |key: &str, _: &AddressField| format!("provider:{key}");
        let clean = |s: &str| s.trim().to_string();
        let texts = Texts {
            not_in_list: &not_in_list,
            provider_message: &provider_message,
            clean: &clean,
        };
        resolve(
            set,
            &schema(),
            sent,
            &submitted_components(set, sent),
            normalized,
            &texts,
        )
    }

    fn matched(code: &str, name: &str) -> MatchedComponent {
        MatchedComponent {
            code: code.into(),
            name: name.into(),
        }
    }

    #[test]
    fn codes_of_the_wrong_shape_are_dropped_and_names_cut() {
        assert_eq!(clean_code(" 01 ").as_deref(), Some("01"));
        assert_eq!(clean_code("a.b_c-9").as_deref(), Some("a.b_c-9"));
        assert_eq!(clean_code("1 OR 1=1"), None);
        assert_eq!(clean_code(&"9".repeat(65)), None);
        assert_eq!(clean_code(""), None);
        assert_eq!(clean_name(&"x".repeat(150)).map(|n| n.chars().count()), Some(100));
        assert_eq!(clean_name("   "), None);
        let sent = input(&[
            ("city", "Hà Nội"),
            ("city_code", "<b>"),
            ("ward", ""),
            ("ward_code", ""),
        ]);
        let components = submitted_components(&set(true), &sent);
        assert_eq!(components.len(), 1);
        assert_eq!(
            components["province"],
            ComponentInput {
                code: None,
                name: Some("Hà Nội".into())
            }
        );
    }

    #[test]
    fn matched_components_store_official_names_and_meta() {
        let sent = input(&[("city", "ha noi"), ("city_code", "01"), ("ward", "ba dinh")]);
        let normalized = NormalizedAddress {
            components: BTreeMap::from([
                ("province".into(), matched("01", " Thành phố Hà Nội ")),
                ("ward".into(), matched("00004", "Phường Ba Đình")),
            ]),
            errors: BTreeMap::new(),
        };
        let result = texts_run(&set(true), &sent, &normalized);
        assert!(result.passes());
        assert_eq!(result.values["city"], "Thành phố Hà Nội");
        let meta = result.meta.clone().expect("meta");
        assert_eq!(
            (meta.provider.as_str(), meta.data_version.as_str()),
            ("AddressVN", "2026-11-24")
        );
        assert_eq!(meta.components["ward"].code, "00004");
        let data = result.apply_to(AddressData::from([("phone".into(), Some("1".into()))]));
        assert_eq!(data["city"].as_deref(), Some("Thành phố Hà Nội"));
        let stored = data[META_COLUMN].clone().expect("json");
        assert_eq!(AddressMeta::from_json(&stored), Some(meta));
    }

    #[test]
    fn strict_refuses_only_unmatched_selects_and_reasoned_lookups() {
        let sent = input(&[("city", "Atlantis"), ("ward", "Nowhere"), ("postcode", "99999")]);
        let normalized = NormalizedAddress {
            components: BTreeMap::new(),
            errors: BTreeMap::from([("zip".into(), "lang.bad_zip".into())]),
        };
        let strict = texts_run(&set(true), &sent, &normalized);
        assert_eq!(strict.errors.len(), 2);
        assert_eq!(strict.errors["city"], "not-in-list:city");
        assert_eq!(strict.errors["postcode"], "provider:lang.bad_zip");
        assert!(strict.meta.is_none() && strict.values.is_empty());
        let lenient = texts_run(&set(false), &sent, &normalized);
        assert!(lenient.passes());
        assert!(lenient.meta.is_none());
        assert!(lenient.values.is_empty(), "names stay as typed");
    }

    #[test]
    fn an_editable_derived_line_keeps_the_typed_text_and_its_code_while_it_starts_with_the_match() {
        let normalized = NormalizedAddress {
            components: BTreeMap::from([("town".into(), matched("T1", "Chiyoda"))]),
            errors: BTreeMap::new(),
        };
        let kept = texts_run(&set(true), &input(&[("address2", "Chiyoda 1-1")]), &normalized);
        assert!(!kept.values.contains_key("address2"));
        assert_eq!(kept.meta.map(|m| m.components.len()), Some(1));
        let dropped = texts_run(&set(true), &input(&[("address2", "Elsewhere")]), &normalized);
        assert!(dropped.meta.is_none());
    }

    #[test]
    fn meta_reading_tolerates_missing_keys() {
        assert!(AddressMeta::from_json("null").is_none());
        assert!(AddressMeta::from_json(r#"{"components":{}}"#).is_none());
        assert!(AddressMeta::from_json(r#"{"components":{"a":{"name":"x"}}}"#).is_none());
        let meta = AddressMeta::from_json(r#"{"components":{"a":{"code":"1"}}}"#).expect("coded");
        assert_eq!(meta.components["a"].name, "");
        assert_eq!(meta.provider, "");
    }

    #[test]
    fn changes_are_detected_from_codes_and_edited_fields() {
        let current = BTreeMap::from([("city".to_string(), "Hà Nội".to_string())]);
        assert!(!address_changed(
            &input(&[("city", " Hà Nội "), ("note", "x")]),
            &current
        ));
        assert!(address_changed(&input(&[("city", "Huế")]), &current));
        assert!(address_changed(&input(&[("city_code", "01")]), &current));
        assert!(address_changed(&input(&[("country", "VN")]), &current));
        assert!(sent_address_field(&input(&[("ward", "")])));
        assert!(!sent_address_field(&input(&[("country", "VN")])));
        assert!(sent_mapped_field(&set(true), &input(&[("city_code", "01")])));
        assert!(!sent_mapped_field(&set(true), &input(&[("address1", "x")])));
    }
}
