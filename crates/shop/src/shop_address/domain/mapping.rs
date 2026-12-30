//! Field ↔ component mapping of a country: stored as JSON in `address_mapping_<CC>` (GLOBAL plus store
//! override), falling back to the provider's default; one field takes one component and a child component needs
//! its parent mapped (S-Cart PHP `AddressMapping`).
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-field-mapping
// @aidlc-adr ADR-shop-address-capability-provider-contract

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::field::MAPPABLE_FIELDS;
use crate::shop_address::contract::AddressSchema;

/// Configuration key of the mapping of `country`.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub fn config_key(country: &str) -> String {
    format!("address_mapping_{}", country.trim().to_uppercase())
}

/// A stored row: either `{component, editable}` or a bare component key.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
enum StoredRow {
    Full {
        #[serde(default)]
        component: String,
        #[serde(default)]
        editable: Option<bool>,
    },
    Bare(String),
}

/// A mapping as stored, tolerant of missing keys.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct StoredMapping {
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    strict: Option<bool>,
    #[serde(default)]
    fields: Option<BTreeMap<String, StoredRow>>,
}

impl StoredMapping {
    /// Parses a stored value; empty or not a JSON object → `None` (the provider default applies).
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.trim().is_empty() {
            return None;
        }
        serde_json::from_str::<Self>(raw).ok()
    }

    /// The provider the mapping was saved for (`None` = any).
    pub fn provider(&self) -> Option<&str> {
        self.provider.as_deref().filter(|p| !p.is_empty())
    }
}

/// One effective row.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MappingRow {
    /// Component key.
    pub component: String,
    /// Whether the shopper may change a prefilled value.
    pub editable: bool,
}

/// The mapping in force for a store and country.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EffectiveMapping {
    /// Provider id.
    pub provider: String,
    /// Refuse unmatched list values.
    pub strict: bool,
    /// Field => row.
    pub fields: BTreeMap<String, MappingRow>,
    /// Whether a stored mapping applies (otherwise the provider default).
    pub stored: bool,
}

/// The mapping in force: `stored` when it was saved for this provider (or none in particular), else the provider
/// default; unknown fields, unknown components and a component used twice are dropped.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub fn effective(stored: Option<&StoredMapping>, schema: &AddressSchema, provider: &str) -> EffectiveMapping {
    let usable = stored.filter(|s| s.fields.is_some() && s.provider().is_none_or(|p| p == provider));
    let editable_by_default = |field: &str| schema.default_editable.iter().any(|f| f == field);
    let rows: Vec<(String, MappingRow)> = match usable.and_then(|s| s.fields.as_ref()) {
        Some(fields) => fields
            .iter()
            .map(|(field, row)| {
                let (component, editable) = match row {
                    StoredRow::Full { component, editable } => (component.clone(), *editable),
                    StoredRow::Bare(component) => (component.clone(), None),
                };
                let editable = editable.unwrap_or_else(|| editable_by_default(field));
                (field.clone(), MappingRow { component, editable })
            })
            .collect(),
        None => schema
            .default_mapping
            .iter()
            .map(|(field, component)| {
                let row = MappingRow {
                    component: component.clone(),
                    editable: editable_by_default(field),
                };
                (field.clone(), row)
            })
            .collect(),
    };
    let mut used = BTreeSet::new();
    let mut fields = BTreeMap::new();
    for field in MAPPABLE_FIELDS {
        let Some((_, row)) = rows.iter().find(|(f, _)| f == field) else {
            continue;
        };
        if schema.component(&row.component).is_none() || !used.insert(row.component.clone()) {
            continue;
        }
        fields.insert(field.to_string(), row.clone());
    }
    EffectiveMapping {
        provider: provider.to_string(),
        strict: usable.and_then(|s| s.strict).unwrap_or(true),
        fields,
        stored: usable.is_some(),
    }
}

/// Why a mapping row cannot be saved.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MappingProblem {
    /// Unknown field or component.
    UnknownComponent,
    /// The component already feeds another field.
    ComponentUsedTwice,
    /// The parent component feeds no field.
    ParentNotMapped,
}

impl MappingProblem {
    /// Translation key of the message.
    pub fn message_key(self) -> &'static str {
        match self {
            MappingProblem::UnknownComponent => "admin.address_mapping.unknown_component",
            MappingProblem::ComponentUsedTwice => "admin.address_mapping.component_used_twice",
            MappingProblem::ParentNotMapped => "admin.address_mapping.parent_not_mapped",
        }
    }
}

/// Problems of `rows` (field => component key, empty = typed), checked in field order.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub fn problems(schema: &AddressSchema, rows: &BTreeMap<String, String>) -> BTreeMap<String, MappingProblem> {
    let mut found = BTreeMap::new();
    for field in rows.keys().filter(|f| !MAPPABLE_FIELDS.contains(&f.as_str())) {
        if rows.get(field).is_some_and(|c| !c.is_empty()) {
            found.insert(field.clone(), MappingProblem::UnknownComponent);
        }
    }
    let mut used: BTreeMap<&str, &str> = BTreeMap::new();
    for field in MAPPABLE_FIELDS {
        let Some(component) = rows.get(field).filter(|c| !c.is_empty()) else {
            continue;
        };
        if schema.component(component).is_none() {
            found.insert(field.to_string(), MappingProblem::UnknownComponent);
        } else if used.contains_key(component.as_str()) {
            found.insert(field.to_string(), MappingProblem::ComponentUsedTwice);
        } else {
            used.insert(component, field);
        }
    }
    for (component, field) in &used {
        let parent = schema.component(component).and_then(|c| c.parent.as_deref());
        if parent.is_some_and(|p| !used.contains_key(p)) {
            found.insert((*field).to_string(), MappingProblem::ParentNotMapped);
        }
    }
    found
}

/// JSON value saved for a mapping (rows in field order, empty components dropped).
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub fn encode(provider: &str, strict: bool, rows: &BTreeMap<String, MappingRow>) -> String {
    let fields: serde_json::Map<String, serde_json::Value> = MAPPABLE_FIELDS
        .into_iter()
        .filter_map(|field| {
            let row = rows.get(field).filter(|r| !r.component.is_empty())?;
            Some((
                field.to_string(),
                serde_json::json!({ "component": row.component, "editable": row.editable }),
            ))
        })
        .collect();
    serde_json::json!({ "provider": provider, "strict": strict, "fields": fields }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shop_address::contract::{AddressComponent, ComponentKind};

    fn schema() -> AddressSchema {
        AddressSchema {
            country: "VN".into(),
            data_version: "2026-11-24".into(),
            components: vec![
                AddressComponent::new("province", "p", ComponentKind::List),
                AddressComponent::new("ward", "w", ComponentKind::List).under("province"),
                AddressComponent::new("street", "s", ComponentKind::Derived),
            ],
            default_mapping: BTreeMap::from([
                ("city".to_string(), "province".to_string()),
                ("ward".to_string(), "ward".to_string()),
            ]),
            default_editable: vec!["address1".into()],
        }
    }

    #[test]
    fn without_a_stored_mapping_the_provider_default_applies_strictly() {
        let mapping = effective(None, &schema(), "AddressVN");
        assert!(!mapping.stored);
        assert!(mapping.strict);
        assert_eq!(mapping.fields["city"].component, "province");
        assert_eq!(mapping.fields["ward"].component, "ward");
        assert_eq!(config_key(" vn "), "address_mapping_VN");
    }

    #[test]
    fn a_stored_mapping_wins_unless_saved_for_another_provider() {
        let raw = r#"{"provider":"AddressVN","strict":false,"fields":{"district":{"component":"province"},"address1":"street","ward":{"component":"ward","editable":true},"bogus":"x"}}"#;
        let stored = StoredMapping::parse(raw).expect("valid");
        let mapping = effective(Some(&stored), &schema(), "AddressVN");
        assert!(mapping.stored);
        assert!(!mapping.strict);
        assert_eq!(
            mapping.fields.keys().collect::<Vec<_>>(),
            ["address1", "district", "ward"]
        );
        assert!(mapping.fields["address1"].editable, "default editable list applies");
        let other = effective(Some(&stored), &schema(), "OtherVN");
        assert!(!other.stored);
        assert_eq!(other.fields["city"].component, "province");
    }

    #[test]
    fn effective_rows_drop_unknown_and_repeated_components() {
        let raw = r#"{"fields":{"city":"province","district":"province","ward":"nope"}}"#;
        let mapping = effective(StoredMapping::parse(raw).as_ref(), &schema(), "AddressVN");
        assert_eq!(mapping.fields.len(), 1);
        assert_eq!(mapping.fields["city"].component, "province");
        assert!(StoredMapping::parse("").is_none());
        assert!(StoredMapping::parse("[1,2]").is_none());
    }

    #[test]
    fn problems_name_the_rule_each_row_breaks() {
        let rows = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(f, c)| (f.to_string(), c.to_string()))
                .collect::<BTreeMap<_, _>>()
        };
        assert!(problems(&schema(), &rows(&[("city", "province"), ("ward", "ward")])).is_empty());
        let twice = problems(&schema(), &rows(&[("city", "province"), ("district", "province")]));
        assert_eq!(twice.get("district"), Some(&MappingProblem::ComponentUsedTwice));
        let orphan = problems(&schema(), &rows(&[("ward", "ward")]));
        assert_eq!(orphan.get("ward"), Some(&MappingProblem::ParentNotMapped));
        let unknown = problems(
            &schema(),
            &rows(&[("city", "nope"), ("country", "province"), ("address2", "")]),
        );
        assert_eq!(unknown.get("city"), Some(&MappingProblem::UnknownComponent));
        assert_eq!(unknown.get("country"), Some(&MappingProblem::UnknownComponent));
        assert_eq!(unknown.len(), 2);
        assert_eq!(
            MappingProblem::ParentNotMapped.message_key(),
            "admin.address_mapping.parent_not_mapped"
        );
    }

    #[test]
    fn encoding_keeps_field_order_and_round_trips() {
        let rows = BTreeMap::from([
            (
                "ward".to_string(),
                MappingRow {
                    component: "ward".into(),
                    editable: false,
                },
            ),
            (
                "city".to_string(),
                MappingRow {
                    component: "province".into(),
                    editable: false,
                },
            ),
            (
                "address2".to_string(),
                MappingRow {
                    component: String::new(),
                    editable: true,
                },
            ),
        ]);
        let json = encode("AddressVN", true, &rows);
        let value: serde_json::Value = serde_json::from_str(&json).expect("json");
        assert_eq!(
            value,
            serde_json::json!({
                "provider": "AddressVN",
                "strict": true,
                "fields": {
                    "city": { "component": "province", "editable": false },
                    "ward": { "component": "ward", "editable": false }
                }
            })
        );
        let back = effective(StoredMapping::parse(&json).as_ref(), &schema(), "AddressVN");
        assert!(back.stored);
        assert_eq!(back.fields.len(), 2);
    }
}
