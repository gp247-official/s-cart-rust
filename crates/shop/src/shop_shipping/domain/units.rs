//! Weights to whole grams and lengths to whole centimetres (S-Cart PHP `WeightConverter`, `LengthConverter`;
//! vector `shop-shipping_units`).
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-product-profile
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

use std::str::FromStr;

use gp247_core::kernel::money::round_half_away;
use laravel::numeric::Decimal;

/// Grams in one unit of each weight class.
const GRAMS_PER_UNIT: [(&str, &str); 12] = [
    ("g", "1"),
    ("gr", "1"),
    ("gram", "1"),
    ("grams", "1"),
    ("kg", "1000"),
    ("kilogram", "1000"),
    ("kilograms", "1000"),
    ("lb", "453.59237"),
    ("lbs", "453.59237"),
    ("pound", "453.59237"),
    ("oz", "28.349523125"),
    ("ounce", "28.349523125"),
];

/// Centimetres in one unit of each length class.
const CM_PER_UNIT: [(&str, &str); 10] = [
    ("mm", "0.1"),
    ("millimeter", "0.1"),
    ("cm", "1"),
    ("centimeter", "1"),
    ("m", "100"),
    ("meter", "100"),
    ("in", "2.54"),
    ("inch", "2.54"),
    ("ft", "30.48"),
    ("foot", "30.48"),
];

/// Characters PHP `trim()` removes.
const PHP_TRIM: [char; 6] = [' ', '\t', '\n', '\r', '\0', '\x0B'];

/// Whole grams of `value` in `class` (unknown or empty class = grams; not a positive number = 0).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn to_grams(value: &str, class: &str) -> u32 {
    convert(value, class, &GRAMS_PER_UNIT).unwrap_or(0)
}

/// Whole centimetres of `value` in `class` (unknown or empty class = cm); a real dimension is at least 1.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn to_cm(value: &str, class: &str) -> u32 {
    convert(value, class, &CM_PER_UNIT).map_or(0, |whole| whole.max(1))
}

/// `value × factor(class)` rounded half away from zero; `None` when `value` is not a positive number.
fn convert(value: &str, class: &str, table: &[(&str, &str)]) -> Option<u32> {
    let number = Decimal::from_str(value.trim_matches(PHP_TRIM)).ok()?;
    if number <= Decimal::from(0) {
        return None;
    }
    let class = class.trim_matches(PHP_TRIM).to_ascii_lowercase();
    let factor = table
        .iter()
        .find(|(name, _)| *name == class)
        .and_then(|(_, f)| Decimal::from_str(f).ok())
        .unwrap_or_else(|| Decimal::from(1));
    let whole = round_half_away(&(&number * &factor), 0).to_i64()?;
    Some(u32::try_from(whole).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn php_units_vector() {
        let doc: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/vectors/shop-shipping_units.json")).unwrap();
        for case in doc["cases"].as_array().unwrap() {
            let input = &case["input"];
            let (value, class) = (input["value"].as_str().unwrap(), input["class"].as_str().unwrap());
            match case["kind"].as_str().unwrap() {
                "weight" => assert_eq!(
                    u64::from(to_grams(value, class)),
                    case["expected"]["grams"].as_u64().unwrap(),
                    "{}",
                    case["name"]
                ),
                _ => assert_eq!(
                    u64::from(to_cm(value, class)),
                    case["expected"]["cm"].as_u64().unwrap(),
                    "{}",
                    case["name"]
                ),
            }
        }
    }
}
