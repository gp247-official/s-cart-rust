//! Rules of the shipping profile of a line of goods, shared by quoting and booking (S-Cart PHP
//! `ShippingItemFactory`): digital goods do not ship, the barcode priority, the readable variant, the weight of a
//! bundle and the rescaling of lines to a weighed parcel.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-product-profile
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

use std::collections::BTreeMap;

use gp247_core::kernel::money::round_half_away;
use laravel::numeric::Decimal;

use crate::shop_shipping::contract::ShippingItem;

/// Product types that never go into a parcel.
const NOT_SHIPPED: [&str; 2] = ["download", "digital"];

/// Product kind of a bundle built from other products (`GP247_PRODUCT_BUILD`).
pub const KIND_BUILD: i32 = 1;

/// Whether a product of `product_type` is shipped.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn is_shipped(product_type: &str) -> bool {
    let lowered = product_type.to_ascii_lowercase();
    !NOT_SHIPPED.contains(&lowered.as_str())
}

/// The first non-blank of EAN, UPC, JAN, ISBN, trimmed.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn barcode(ean: &str, upc: &str, jan: &str, isbn: &str) -> String {
    [ean, upc, jan, isbn]
        .into_iter()
        .map(str::trim)
        .find(|code| !code.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// Readable chosen options: `group: label` joined by `, ` in option order (`{"1":"Xanh__0","2":"M__5000"}` with
/// groups `Màu`, `Size` → `Màu: Xanh, Size: M`). The label is the text before `__`; blank labels are skipped; a group
/// without a name shows the label alone.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn variant(options: &[(String, String)], group_names: &BTreeMap<String, String>) -> String {
    options
        .iter()
        .filter_map(|(group_id, value)| {
            let label = value.split("__").next().unwrap_or_default().trim();
            if label.is_empty() {
                return None;
            }
            Some(
                match group_names.get(group_id).map(|g| g.trim()).filter(|g| !g.is_empty()) {
                    Some(group) => format!("{group}: {label}"),
                    None => label.to_string(),
                },
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parses the options of a cart or order line (a JSON object `group id => "label__price"`) in their written order.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn parse_options(raw: &str) -> Vec<(String, String)> {
    serde_json::from_str::<OrderedOptions>(raw)
        .map(|o| o.0)
        .unwrap_or_default()
}

/// A JSON object read as pairs in written order (a JSON map would sort its keys).
struct OrderedOptions(Vec<(String, String)>);

impl<'de> serde::Deserialize<'de> for OrderedOptions {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Pairs;

        impl<'de> serde::de::Visitor<'de> for Pairs {
            type Value = OrderedOptions;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object of options")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut pairs = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, serde_json::Value>()? {
                    let text = match value {
                        serde_json::Value::String(s) => s,
                        other => other.to_string(),
                    };
                    pairs.push((key, text));
                }
                Ok(OrderedOptions(pairs))
            }
        }

        deserializer.deserialize_map(Pairs)
    }
}

/// Quantity of a bundle part: at least one, rounded half away from zero.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn part_quantity(quantity: &Decimal) -> u32 {
    round_half_away(quantity, 0)
        .to_i64()
        .and_then(|q| u32::try_from(q).ok())
        .unwrap_or(1)
        .max(1)
}

/// Weight of one bundle: Σ part weight × part quantity, where a part without weight counts the store default.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn bundle_weight(parts: &[(u32, u32)], default_grams: u32) -> u32 {
    parts
        .iter()
        .map(|(grams, qty)| u64::from(if *grams > 0 { *grams } else { default_grams }) * u64::from(*qty))
        .sum::<u64>()
        .try_into()
        .unwrap_or(u32::MAX)
}

/// The unit weight: the product's own, else its bundle weight, else the store default.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn unit_weight(own: u32, bundle: Option<u32>, default_grams: u32) -> u32 {
    if own > 0 {
        own
    } else if let Some(sum) = bundle.filter(|s| *s > 0) {
        sum
    } else {
        default_grams
    }
}

/// Scales every line's unit weight so the lines add up to about `target` grams (the weighed parcel); each unit keeps at
/// least 1 g. Nothing changes when `target` or the current total is 0, or they are equal.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn rescale(items: &[ShippingItem], target: u64) -> Vec<ShippingItem> {
    let current: u64 = items.iter().map(ShippingItem::line_weight_grams).sum();
    if target == 0 || current == 0 || target == current {
        return items.to_vec();
    }
    let ratio = Decimal::from(target) / Decimal::from(current);
    items
        .iter()
        .map(|item| {
            let scaled = round_half_away(&(Decimal::from(item.weight_grams) * &ratio), 0)
                .to_i64()
                .and_then(|g| u32::try_from(g).ok())
                .unwrap_or(1)
                .max(1);
            ShippingItem {
                weight_grams: scaled,
                ..item.clone()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;
    use crate::shop_shipping::contract::Money;

    fn item(grams: u32, qty: u32) -> ShippingItem {
        ShippingItem {
            name: "x".into(),
            qty,
            weight_grams: grams,
            unit_value: Money::parse("1", "VND"),
            sku: String::new(),
            length_cm: 0,
            width_cm: 0,
            height_cm: 0,
            product_id: String::new(),
            variant: String::new(),
            barcode: String::new(),
            mpn: String::new(),
            brand: String::new(),
            category: String::new(),
            image_url: String::new(),
            meta: Default::default(),
        }
    }

    #[test]
    fn digital_goods_do_not_ship() {
        assert!(!is_shipped("download") && !is_shipped("Digital"));
        assert!(is_shipped("physical") && is_shipped(""));
    }

    #[test]
    fn barcode_prefers_ean_then_upc_jan_isbn() {
        assert_eq!(barcode(" ", "012", "4900", ""), "012");
        assert_eq!(barcode("", "", "", " 978 "), "978");
        assert_eq!(barcode("", "", "", ""), "");
    }

    #[test]
    fn variant_reads_group_and_label() {
        let groups = BTreeMap::from([
            ("1".to_string(), "Màu".to_string()),
            ("2".to_string(), "Size".to_string()),
        ]);
        let options = parse_options(r#"{"1":"Xanh__0","2":"M__5000","3":"Tặng__0","4":"__0"}"#);
        assert_eq!(variant(&options, &groups), "Màu: Xanh, Size: M, Tặng");
        assert_eq!(variant(&parse_options("not json"), &groups), "");
    }

    #[test]
    fn bundle_parts_without_weight_count_the_default() {
        assert_eq!(bundle_weight(&[(200, 2), (0, 1)], 500), 900);
        assert_eq!(part_quantity(&Decimal::from_str("0").unwrap()), 1);
        assert_eq!(part_quantity(&Decimal::from_str("2.5").unwrap()), 3);
        assert_eq!(unit_weight(0, Some(900), 500), 900);
        assert_eq!(unit_weight(0, Some(0), 500), 500);
        assert_eq!(unit_weight(120, Some(900), 500), 120);
    }

    #[test]
    fn rescaling_follows_the_weighed_parcel() {
        let items = [item(300, 2), item(400, 1)];
        let scaled = rescale(&items, 2000);
        assert_eq!(scaled[0].weight_grams, 600);
        assert_eq!(scaled[1].weight_grams, 800);
        assert_eq!(rescale(&items, 0), items.to_vec());
        assert_eq!(rescale(&[item(10, 1)], 1)[0].weight_grams, 1);
    }
}
