//! Variant options stored on an order line (S-Cart PHP `gp247_cart_options_complete`, ADR
//! `storefront_order-attribute-slug-encoding`): `{"<group id>":"name__add_price[__slug]"}`, describing the line only —
//! the line price already includes every add-on and is never rebuilt from this text.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-item-attribute-select
// @aidlc-story US-SADM-order-attribute-display
// @aidlc-story US-SADM-order-attribute-slug
// @aidlc-adr ADR-shop-admin-order-service-layer

use std::collections::{BTreeMap, HashMap};

use laravel::numeric::Decimal;
use serde::Serialize;

/// Stored value of a line without options (DO11: one form, never `null`).
pub const EMPTY: &str = "[]";
/// Separator of the parts of a stored option.
const SEPARATOR: &str = "__";

/// An option of a product as the database has it.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-item-attribute-select
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductOption {
    /// Attribute group id.
    pub group_id: String,
    /// Option name.
    pub name: String,
    /// Extra price of the option (order currency on the admin form, as in PHP).
    pub add_price: Decimal,
    /// Variant slug (may be empty).
    pub slug: String,
}

/// Why the chosen options do not fit the product.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-item-attribute-select
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionProblem {
    /// A group of the product has no choice (`cart.please_select_attribute`).
    Missing,
    /// A choice that is not one of the product's options.
    Unknown,
}

/// The options chosen for a line, rebuilt from the product (the client only names the option of each group).
///
/// # Errors
///
/// [`OptionProblem::Missing`] when a group of the product has no choice, [`OptionProblem::Unknown`] for a group or
/// option name the product does not have.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-item-attribute-select
pub fn choose(
    product_options: &[ProductOption],
    chosen: &BTreeMap<String, String>,
) -> Result<Vec<ProductOption>, OptionProblem> {
    let mut picked = Vec::with_capacity(chosen.len());
    for (group, name) in chosen {
        let option = product_options
            .iter()
            .find(|o| &o.group_id == group && o.name == *name)
            .ok_or(OptionProblem::Unknown)?;
        picked.push(option.clone());
    }
    if product_options.iter().any(|o| !chosen.contains_key(&o.group_id)) {
        return Err(OptionProblem::Missing);
    }
    Ok(picked)
}

/// Sum of the extra prices of `options`.
pub fn added_price(options: &[ProductOption]) -> Decimal {
    options.iter().fold(Decimal::from(0), |sum, o| sum + &o.add_price)
}

/// The stored JSON of `options` (`[]` when none).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-attribute-slug
pub fn encode(options: &[ProductOption]) -> String {
    if options.is_empty() {
        return EMPTY.to_string();
    }
    let map: BTreeMap<&str, String> = options
        .iter()
        .map(|o| {
            let mut value = format!("{}{SEPARATOR}{}", o.name, o.add_price);
            if !o.slug.is_empty() {
                value.push_str(SEPARATOR);
                value.push_str(&o.slug);
            }
            (o.group_id.as_str(), value)
        })
        .collect();
    serde_json::to_string(&map).unwrap_or_else(|_| EMPTY.to_string())
}

/// One stored option read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredOption {
    /// Attribute group id.
    pub group_id: String,
    /// Option name.
    pub name: String,
    /// Extra price (zero when absent or unreadable).
    pub add_price: Decimal,
    /// Variant slug (third part; empty on two-part values of older orders).
    pub slug: String,
}

/// Reads a stored value; `null`, `[]`, an empty text or broken JSON give no option.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-attribute-display
pub fn decode(raw: Option<&str>) -> Vec<StoredOption> {
    let Some(raw) = raw.map(str::trim).filter(|r| !r.is_empty()) else {
        return Vec::new();
    };
    let Ok(map) = serde_json::from_str::<BTreeMap<String, serde_json::Value>>(raw) else {
        return Vec::new();
    };
    map.into_iter()
        .filter_map(|(group_id, value)| {
            let text = value.as_str()?.to_string();
            let mut parts = text.splitn(3, SEPARATOR);
            let name = parts.next().unwrap_or_default().to_string();
            let add_price = parts
                .next()
                .and_then(|p| p.trim().parse::<Decimal>().ok())
                .unwrap_or_else(|| Decimal::from(0));
            let slug = parts.next().unwrap_or_default().to_string();
            Some(StoredOption {
                group_id,
                name,
                add_price,
                slug,
            })
        })
        .collect()
}

/// An option as the order screens show it (read-only).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-attribute-display
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionView {
    /// Group name, or `#<id>` when the group was deleted.
    pub group: String,
    /// Option name.
    pub value: String,
    /// Extra price, only when above zero.
    pub add_price: Option<String>,
    /// The same extra price as a number.
    pub add_price_value: Option<String>,
    /// Variant slug, only when present.
    pub slug: Option<String>,
}

/// The view of a stored value, with group names loaded once for the order.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-attribute-display
pub fn view(
    raw: Option<&str>,
    group_names: &HashMap<String, String>,
    shown: impl Fn(&Decimal) -> String,
) -> Vec<OptionView> {
    decode(raw)
        .into_iter()
        .map(|o| OptionView {
            group: group_names
                .get(&o.group_id)
                .cloned()
                .unwrap_or_else(|| format!("#{}", o.group_id)),
            value: o.name,
            add_price: (o.add_price > Decimal::from(0)).then(|| shown(&o.add_price)),
            add_price_value: (o.add_price > Decimal::from(0)).then(|| o.add_price.to_string()),
            slug: (!o.slug.is_empty()).then_some(o.slug),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(group: &str, name: &str, price: &str, slug: &str) -> ProductOption {
        ProductOption {
            group_id: group.into(),
            name: name.into(),
            add_price: price.parse().unwrap(),
            slug: slug.into(),
        }
    }

    fn product() -> Vec<ProductOption> {
        vec![
            option("1", "Red", "0.00", "red"),
            option("1", "Blue", "5.00", ""),
            option("2", "XL", "10.00", "xl"),
        ]
    }

    #[test]
    fn every_group_must_be_chosen_with_one_of_its_options() {
        let chosen = BTreeMap::from([("1".to_string(), "Blue".to_string())]);
        assert_eq!(choose(&product(), &chosen), Err(OptionProblem::Missing));
        let wrong = BTreeMap::from([("1".to_string(), "Green".to_string()), ("2".into(), "XL".into())]);
        assert_eq!(choose(&product(), &wrong), Err(OptionProblem::Unknown));
        let ok = BTreeMap::from([("1".to_string(), "Blue".to_string()), ("2".into(), "XL".into())]);
        let picked = choose(&product(), &ok).unwrap();
        assert_eq!(added_price(&picked), "15.00".parse::<Decimal>().unwrap());
    }

    #[test]
    fn a_product_without_options_needs_no_choice_and_stores_an_empty_list() {
        assert_eq!(choose(&[], &BTreeMap::new()), Ok(vec![]));
        assert_eq!(encode(&[]), "[]");
    }

    #[test]
    fn options_are_stored_with_price_and_slug_only_when_present() {
        let stored = encode(&[option("2", "XL", "10.00", "xl"), option("1", "Blue", "5.00", "")]);
        assert_eq!(stored, r#"{"1":"Blue__5.00","2":"XL__10.00__xl"}"#);
        let back = decode(Some(&stored));
        assert_eq!(back[0].slug, "");
        assert_eq!(back[1].slug, "xl");
        assert_eq!(back[1].add_price, "10.00".parse::<Decimal>().unwrap());
    }

    #[test]
    fn unreadable_values_show_nothing() {
        for raw in [None, Some(""), Some("[]"), Some("not json"), Some("null")] {
            assert!(decode(raw).is_empty(), "{raw:?}");
        }
    }

    #[test]
    fn the_view_names_groups_and_hides_zero_prices() {
        let names = HashMap::from([("1".to_string(), "Color".to_string())]);
        let shown = view(
            Some(r#"{"1":"Red__0.00__red","9":"XL__10.00"}"#),
            &names,
            Decimal::to_string,
        );
        assert_eq!(shown[0].group, "Color");
        assert_eq!(shown[0].add_price, None);
        assert_eq!(shown[0].slug.as_deref(), Some("red"));
        assert_eq!(shown[1].group, "#9");
        assert_eq!(shown[1].add_price.as_deref(), Some("10.00"));
        assert_eq!(shown[1].slug, None);
    }
}
