//! What the address mapping screen still lacks for the form to work as configured (S-Cart PHP
//! `AddressSettings::readiness`): every check is listed, passed ones included.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-readiness-check

use serde::Serialize;

use super::mapping::EffectiveMapping;

/// Storefront pages with an address form; a template's own copy of one may predate the shared address block.
///
/// AI-DLC: unit shop-address · story US-shop-address-readiness-check
pub const ADDRESS_VIEWS: [&str; 4] = [
    "auth/register.html",
    "account/change_infomation.html",
    "account/address_list.html",
    "screen/shop_checkout.html",
];

/// Name of the shared address block, which a page using it always mentions.
const SHARED_BLOCK: &str = "shop_address_fields";

/// Whether a page with this `source` prints addresses with the shared block.
///
/// AI-DLC: unit shop-address · story US-shop-address-readiness-check
pub fn uses_shared_block(source: &str) -> bool {
    source.contains(SHARED_BLOCK)
}

/// Outcome of one check.
///
/// AI-DLC: unit shop-address · story US-shop-address-readiness-check
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    /// Passed.
    Ok,
    /// Works with a limitation.
    Warning,
    /// The form will not work as mapped.
    Error,
}

/// Where a failed check is fixed.
///
/// AI-DLC: unit shop-address · story US-shop-address-readiness-check
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fix {
    /// The customer field switches.
    CustomerFields,
}

/// One check.
///
/// AI-DLC: unit shop-address · story US-shop-address-readiness-check
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// Stable key.
    pub key: &'static str,
    /// Outcome.
    pub state: CheckState,
    /// Translation key of the message.
    pub message_key: &'static str,
    /// Fields the message names (switched-off fields).
    pub fields: Vec<String>,
    /// Where to fix it.
    pub fix: Option<Fix>,
}

impl Check {
    fn new(key: &'static str, state: CheckState, message_key: &'static str) -> Self {
        Self {
            key,
            state,
            message_key,
            fields: Vec::new(),
            fix: None,
        }
    }
}

/// Facts the checks read, loaded beforehand.
///
/// AI-DLC: unit shop-address · story US-shop-address-readiness-check
pub struct ReadinessInput<'a> {
    /// Mapping in force (`None` = no provider serves the country).
    pub mapping: Option<&'a EffectiveMapping>,
    /// Whether the mapping has a child mapped without its parent.
    pub orphaned_child: bool,
    /// Whether a field is switched on.
    pub field_shown: &'a dyn Fn(&str) -> bool,
    /// Countries a provider serves for the store.
    pub served_count: usize,
    /// Storefront views of the store's template that print addresses without the shared block.
    pub stale_views: &'a [String],
}

/// Every check for one store and country.
///
/// AI-DLC: unit shop-address · story US-shop-address-readiness-check
pub fn checks(input: &ReadinessInput<'_>) -> Vec<Check> {
    let Some(mapping) = input.mapping else {
        return vec![Check::new(
            "provider",
            CheckState::Warning,
            "admin.address_mapping.no_provider",
        )];
    };
    let mut out = Vec::new();
    let off: Vec<String> = mapping
        .fields
        .keys()
        .filter(|f| !(input.field_shown)(f))
        .cloned()
        .collect();
    out.push(if off.is_empty() {
        Check::new("fields_on", CheckState::Ok, "admin.address_mapping.fields_on")
    } else {
        Check {
            fields: off,
            fix: Some(Fix::CustomerFields),
            ..Check::new("fields_on", CheckState::Error, "admin.address_mapping.fields_off")
        }
    });
    out.push(if input.orphaned_child {
        Check::new("parents", CheckState::Error, "admin.address_mapping.parent_not_mapped")
    } else {
        Check::new("parents", CheckState::Ok, "admin.address_mapping.parents_ok")
    });
    if !(input.field_shown)("country") && input.served_count > 1 {
        out.push(Check {
            fix: Some(Fix::CustomerFields),
            ..Check::new(
                "country_hidden",
                CheckState::Warning,
                "admin.address_mapping.country_hidden",
            )
        });
    }
    if !input.stale_views.is_empty() {
        out.push(Check {
            fields: input.stale_views.to_vec(),
            ..Check::new("template", CheckState::Warning, "admin.address_mapping.template_stale")
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::shop_address::domain::mapping::MappingRow;

    fn mapping() -> EffectiveMapping {
        EffectiveMapping {
            provider: "AddressVN".into(),
            strict: true,
            fields: BTreeMap::from([
                (
                    "city".to_string(),
                    MappingRow {
                        component: "province".into(),
                        editable: false,
                    },
                ),
                (
                    "ward".to_string(),
                    MappingRow {
                        component: "ward".into(),
                        editable: false,
                    },
                ),
            ]),
            stored: false,
        }
    }

    #[test]
    fn the_checked_pages_are_platform_pages_using_the_shared_block() {
        for view in ADDRESS_VIEWS {
            let page = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("resources/theme/base")
                .join(view);
            assert!(uses_shared_block(&std::fs::read_to_string(page).unwrap()), "{view}");
        }
        assert!(!uses_shared_block(r#"<input name="city">"#));
    }

    #[test]
    fn without_a_provider_only_that_is_reported() {
        let shown = |_: &str| true;
        let found = checks(&ReadinessInput {
            mapping: None,
            orphaned_child: false,
            field_shown: &shown,
            served_count: 0,
            stale_views: &[],
        });
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].key, found[0].state), ("provider", CheckState::Warning));
    }

    #[test]
    fn passed_checks_are_listed_too() {
        let shown = |_: &str| true;
        let mapping = mapping();
        let found = checks(&ReadinessInput {
            mapping: Some(&mapping),
            orphaned_child: false,
            field_shown: &shown,
            served_count: 2,
            stale_views: &[],
        });
        let states: Vec<_> = found.iter().map(|c| (c.key, c.state)).collect();
        assert_eq!(states, [("fields_on", CheckState::Ok), ("parents", CheckState::Ok)]);
    }

    #[test]
    fn switched_off_fields_orphans_a_hidden_country_and_stale_views_are_reported() {
        let shown = |f: &str| f == "city";
        let mapping = mapping();
        let stale = vec!["account/address.jinja".to_string()];
        let found = checks(&ReadinessInput {
            mapping: Some(&mapping),
            orphaned_child: true,
            field_shown: &shown,
            served_count: 2,
            stale_views: &stale,
        });
        assert_eq!(found[0].state, CheckState::Error);
        assert_eq!(found[0].fields, ["ward"]);
        assert_eq!(found[0].fix, Some(Fix::CustomerFields));
        assert_eq!((found[1].key, found[1].state), ("parents", CheckState::Error));
        assert_eq!((found[2].key, found[2].state), ("country_hidden", CheckState::Warning));
        assert_eq!(found[3].fields, stale);
    }
}
