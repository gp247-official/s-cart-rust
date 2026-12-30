//! Resolves the address fields of a form (S-Cart PHP `AddressForm::resolve`): which fields show, which are required,
//! their order, label, input kind and rule. Without a provider — or when it failed — every field is free text with
//! the rules forms always had.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-unified-field-rules
// @aidlc-story US-shop-address-free-text-fallback
// @aidlc-story US-shop-address-postcode-lookup
// @aidlc-adr ADR-shop-address-capability-provider-contract

use std::collections::BTreeMap;

use super::field::{AddressField, AddressFieldSet, Context, FIELD_ORDER, FieldRule, InputKind};
use super::mapping::EffectiveMapping;
use super::switches::Switch;
use crate::shop_address::contract::{AddressComponent, AddressSchema, ComponentKind};

/// A provider serving a country for the store, with what it can do and the mapping in force.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
#[derive(Debug, Clone, Copy)]
pub struct ServedProvider<'a> {
    /// Provider id.
    pub id: &'a str,
    /// Its schema of the country.
    pub schema: &'a AddressSchema,
    /// Whether it lists options.
    pub lists: bool,
    /// Whether it resolves postcodes.
    pub lookups: bool,
    /// Mapping in force.
    pub mapping: &'a EffectiveMapping,
}

impl ServedProvider<'_> {
    /// Whether the postcode field is fed by a lookup component this provider can resolve.
    pub fn looks_up_postcodes(&self) -> bool {
        self.lookups
            && self
                .mapping
                .fields
                .get("postcode")
                .and_then(|row| self.schema.component(&row.component))
                .is_some_and(|c| c.kind == ComponentKind::Lookup)
    }
}

/// Upper-case ISO code of a submitted country, `None` when empty.
pub fn clean_country(raw: Option<&str>) -> Option<String> {
    let code = raw.unwrap_or_default().trim().to_uppercase();
    (!code.is_empty()).then_some(code)
}

/// Country the address belongs to: the submitted one, or — when the form hides the country field — the only country
/// a provider serves for the store (a country posted anyway is ignored, otherwise posting an unserved one would turn
/// the checks off).
///
/// AI-DLC: unit shop-address · story US-shop-address-server-normalize
pub fn effective_country(requested: Option<&str>, country_shown: bool, served: &[String]) -> Option<String> {
    if country_shown {
        return clean_country(requested);
    }
    match served {
        [only] => Some(only.clone()),
        _ => None,
    }
}

/// Everything [`resolve`] needs, loaded beforehand.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
#[derive(Debug, Clone, Copy)]
pub struct FormInput<'a> {
    /// Store whose settings apply.
    pub store_id: &'a str,
    /// Context.
    pub context: Context,
    /// Country from [`effective_country`].
    pub country: Option<&'a str>,
    /// Field switches.
    pub switches: &'a BTreeMap<&'static str, Switch>,
    /// Countries a provider serves for the store.
    pub served: &'a [String],
    /// Provider of `country` (`None` = free text).
    pub provider: Option<ServedProvider<'a>>,
    /// Whether a served country looks postcodes up (then the postcode goes right after the country).
    pub postcode_first: bool,
    /// Country codes of the shop.
    pub country_codes: &'a [String],
}

/// The field set of a form; `label` renders a field label from the field name and its component.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
pub fn resolve(input: &FormInput<'_>, label: impl Fn(&str, Option<&AddressComponent>) -> String) -> AddressFieldSet {
    let switch = |name: &str| input.switches.get(name).copied().unwrap_or_default();
    let component_of = input
        .provider
        .map(|p| usable_components(p, &switch))
        .unwrap_or_default();
    let field_of: BTreeMap<&str, &str> = component_of.iter().map(|(f, c)| (c.as_str(), f.as_str())).collect();
    let mut fields = Vec::with_capacity(FIELD_ORDER.len());
    let mut rules = BTreeMap::new();
    for (position, name) in FIELD_ORDER.into_iter().enumerate() {
        let state = switch(name);
        let component = match (input.provider, component_of.get(name)) {
            (Some(p), Some(key)) => p.schema.component(key),
            _ => None,
        };
        let order = match name {
            "country" if !input.served.is_empty() => -2,
            "postcode" if input.postcode_first => -1,
            _ => i32::try_from(position).unwrap_or(i32::MAX),
        };
        let editable = component.is_none_or(|c| {
            c.kind == ComponentKind::Lookup
                || (c.kind != ComponentKind::List
                    && input
                        .provider
                        .and_then(|p| p.mapping.fields.get(name))
                        .is_some_and(|row| row.editable))
        });
        fields.push(AddressField {
            name: name.to_string(),
            show: state.show,
            required: state.required,
            label: label(name, component),
            input: input_kind(component, input.provider),
            component: component.map(|c| c.key.clone()),
            parent_field: component
                .and_then(|c| c.parent.as_deref())
                .and_then(|p| field_of.get(p))
                .map(|f| (*f).to_string()),
            editable,
            order,
        });
        if state.show {
            rules.insert(
                name.to_string(),
                FieldRule::for_field(name, state.required, input.country_codes),
            );
        }
    }
    fields.sort_by_key(|f| f.order);
    AddressFieldSet {
        store_id: input.store_id.to_string(),
        country: input.country.map(str::to_string),
        context: input.context,
        provider: input.provider.map(|p| p.id.to_string()),
        strict: input.provider.is_some_and(|p| p.mapping.strict),
        data_version: input
            .provider
            .map(|p| p.schema.data_version.clone())
            .unwrap_or_default(),
        fields,
        rules,
    }
}

/// Mapping rows that can be honoured: the field is shown, and a child stays only while its parent component feeds
/// a shown field too.
fn usable_components(provider: ServedProvider<'_>, switch: &impl Fn(&str) -> Switch) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = provider
        .mapping
        .fields
        .iter()
        .filter(|(field, _)| switch(field).show)
        .map(|(field, row)| (field.clone(), row.component.clone()))
        .collect();
    loop {
        let orphan = out.iter().find_map(|(field, key)| {
            let parent = provider.schema.component(key).and_then(|c| c.parent.as_deref())?;
            (!out.values().any(|c| c == parent)).then(|| field.clone())
        });
        match orphan {
            Some(field) => {
                out.remove(&field);
            }
            None => return out,
        }
    }
}

/// Input kind of a field fed by `component`.
fn input_kind(component: Option<&AddressComponent>, provider: Option<ServedProvider<'_>>) -> InputKind {
    match (component, provider) {
        (Some(c), Some(p)) if c.kind == ComponentKind::List && p.lists => InputKind::Select,
        (Some(c), Some(p)) if c.kind == ComponentKind::Lookup && p.lookups => InputKind::Lookup,
        _ => InputKind::Text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shop_address::domain::mapping::MappingRow;
    use crate::shop_address::domain::switches::switches;

    fn schema() -> AddressSchema {
        AddressSchema {
            country: "VN".into(),
            data_version: "2026-11-24".into(),
            components: vec![
                AddressComponent::new("province", "lang.province", ComponentKind::List),
                AddressComponent::new("ward", "lang.ward", ComponentKind::List).under("province"),
                AddressComponent::new("zip", "lang.zip", ComponentKind::Lookup),
                AddressComponent::new("town", "lang.town", ComponentKind::Derived),
            ],
            default_mapping: BTreeMap::new(),
            default_editable: Vec::new(),
        }
    }

    fn mapping(rows: &[(&str, &str, bool)]) -> EffectiveMapping {
        EffectiveMapping {
            provider: "P".into(),
            strict: true,
            fields: rows
                .iter()
                .map(|(f, c, e)| {
                    (
                        f.to_string(),
                        MappingRow {
                            component: c.to_string(),
                            editable: *e,
                        },
                    )
                })
                .collect(),
            stored: false,
        }
    }

    fn on(keys: &[&str]) -> impl Fn(&str) -> Option<String> {
        let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        move |key: &str| Some(if keys.iter().any(|k| k == key) { "1" } else { "0" }.to_string())
    }

    fn label(name: &str, component: Option<&AddressComponent>) -> String {
        component.map_or_else(|| format!("customer.{name}"), |c| c.label_key.clone())
    }

    #[test]
    fn without_a_provider_every_field_is_text_in_the_php_order() {
        let switches = switches(
            on(&["customer_city", "customer_address1", "customer_country"]),
            Context::Checkout,
        );
        let codes = vec!["VN".to_string()];
        let set = resolve(
            &FormInput {
                store_id: "1",
                context: Context::Checkout,
                country: Some("VN"),
                switches: &switches,
                served: &[],
                provider: None,
                postcode_first: false,
                country_codes: &codes,
            },
            label,
        );
        let order: Vec<&str> = set.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(order, FIELD_ORDER);
        assert!(set.fields.iter().all(|f| f.input == InputKind::Text && f.editable));
        assert!(!set.has_provider());
        assert!(!set.strict);
        assert_eq!(set.rules.keys().collect::<Vec<_>>(), ["address1", "city", "country"]);
        assert_eq!(set.field("city").map(|f| f.label.as_str()), Some("customer.city"));
    }

    #[test]
    fn a_provider_turns_mapped_fields_into_dependent_selects_and_moves_the_country_first() {
        let switches = switches(
            on(&[
                "customer_city",
                "customer_ward",
                "customer_address1",
                "customer_country",
            ]),
            Context::Checkout,
        );
        let schema = schema();
        let mapping = mapping(&[("city", "province", false), ("ward", "ward", false)]);
        let served = vec!["VN".to_string()];
        let provider = ServedProvider {
            id: "P",
            schema: &schema,
            lists: true,
            lookups: false,
            mapping: &mapping,
        };
        let set = resolve(
            &FormInput {
                store_id: "1",
                context: Context::Checkout,
                country: Some("VN"),
                switches: &switches,
                served: &served,
                provider: Some(provider),
                postcode_first: false,
                country_codes: &served,
            },
            label,
        );
        assert_eq!(set.fields[0].name, "country");
        let ward = set.field("ward").expect("ward");
        assert_eq!(
            (ward.input, ward.parent_field.as_deref()),
            (InputKind::Select, Some("city"))
        );
        assert_eq!(ward.label, "lang.ward");
        assert!(!ward.editable);
        assert!(set.strict);
        assert_eq!(set.data_version, "2026-11-24");
        assert_eq!(set.code_fields(), ["city_code", "ward_code"]);
    }

    #[test]
    fn a_child_whose_parent_field_is_off_falls_back_to_text() {
        let switches = switches(on(&["customer_ward", "customer_address1"]), Context::Checkout);
        let schema = schema();
        let mapping = mapping(&[("city", "province", false), ("ward", "ward", false)]);
        let provider = ServedProvider {
            id: "P",
            schema: &schema,
            lists: true,
            lookups: false,
            mapping: &mapping,
        };
        let set = resolve(
            &FormInput {
                store_id: "1",
                context: Context::Checkout,
                country: Some("VN"),
                switches: &switches,
                served: &["VN".to_string()],
                provider: Some(provider),
                postcode_first: false,
                country_codes: &[],
            },
            label,
        );
        let ward = set.field("ward").expect("ward");
        assert_eq!((ward.input, ward.component.as_deref()), (InputKind::Text, None));
    }

    #[test]
    fn postcode_lookup_goes_right_after_the_country_and_stays_typable() {
        let switches = switches(
            on(&[
                "customer_postcode",
                "customer_country",
                "customer_address1",
                "customer_address2",
            ]),
            Context::Checkout,
        );
        let schema = schema();
        let mapping = mapping(&[
            ("postcode", "zip", false),
            ("address2", "town", true),
            ("city", "province", false),
        ]);
        let provider = ServedProvider {
            id: "P",
            schema: &schema,
            lists: false,
            lookups: true,
            mapping: &mapping,
        };
        assert!(provider.looks_up_postcodes());
        let set = resolve(
            &FormInput {
                store_id: "1",
                context: Context::Checkout,
                country: Some("JP"),
                switches: &switches,
                served: &["JP".to_string()],
                provider: Some(provider),
                postcode_first: true,
                country_codes: &[],
            },
            label,
        );
        let order: Vec<&str> = set.fields.iter().take(3).map(|f| f.name.as_str()).collect();
        assert_eq!(order, ["country", "postcode", "city"]);
        let postcode = set.field("postcode").expect("postcode");
        assert_eq!(postcode.input, InputKind::Lookup);
        assert!(postcode.editable);
        assert!(set.field("address2").expect("address2").editable);
        assert_eq!(set.field("city").map(|f| f.input), Some(InputKind::Text), "city is off");
        assert!(set.code_fields().is_empty() || !set.code_fields().contains(&"postcode_code".to_string()));
    }

    #[test]
    fn a_hidden_country_field_uses_the_only_served_country() {
        let served = vec!["VN".to_string()];
        assert_eq!(effective_country(Some("JP"), false, &served).as_deref(), Some("VN"));
        assert_eq!(effective_country(Some("JP"), false, &[]), None);
        assert_eq!(
            effective_country(Some("JP"), false, &["VN".to_string(), "JP".to_string()]),
            None
        );
        assert_eq!(effective_country(Some(" jp "), true, &served).as_deref(), Some("JP"));
        assert_eq!(effective_country(Some(""), true, &served), None);
    }
}
