//! Shipping settings of a store (S-Cart PHP `ShippingSettings`): the keys, their defaults when a key is missing or
//! blank (mirror of the PHP seed — keys are not seeded), the save-time limits and the pick-up address.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-origin-config
// @aidlc-adr ADR-shop-shipping-settings-tab-and-origin

use crate::shop_shipping::contract::{AddressCodes, ShippingAddress};

/// `gp247_admin_config.group` of the shipping settings.
pub const CONFIG_GROUP: &str = "gp247_cart";
/// `gp247_admin_config.code` of the shipping settings.
pub const CONFIG_CODE: &str = "shipping_config";
/// `group` / `code` of `use_shipping` (an order setting in S-Cart PHP).
pub const USE_SHIPPING_CODE: &str = "order_config";

/// Shipping on/off.
pub const USE_SHIPPING: &str = "use_shipping";
/// Pick-up name.
pub const ORIGIN_NAME: &str = "shipping_origin_name";
/// Pick-up phone.
pub const ORIGIN_PHONE: &str = "shipping_origin_phone";
/// Pick-up country.
pub const ORIGIN_COUNTRY: &str = "shipping_origin_country";
/// Pick-up province.
pub const ORIGIN_PROVINCE: &str = "shipping_origin_province";
/// Pick-up district.
pub const ORIGIN_DISTRICT: &str = "shipping_origin_district";
/// Pick-up ward.
pub const ORIGIN_WARD: &str = "shipping_origin_ward";
/// Pick-up street line.
pub const ORIGIN_ADDRESS: &str = "shipping_origin_address";
/// Catalogue codes of the pick-up address (JSON of `address_meta`).
pub const ORIGIN_META: &str = "shipping_origin_meta";
/// Default unit weight in grams.
pub const DEFAULT_WEIGHT: &str = "shipping_default_weight";
/// Minutes between two tracking syncs.
pub const SYNC_INTERVAL: &str = "shipping_sync_interval";
/// Whether settled COD is recorded automatically.
pub const COD_AUTO_RECORD: &str = "shipping_cod_auto_record";

/// Default unit weight.
pub const DEFAULT_WEIGHT_GRAMS: u32 = 500;
/// Default sync interval.
pub const DEFAULT_SYNC_MINUTES: u32 = 30;
/// Default pick-up country.
pub const DEFAULT_COUNTRY: &str = "VN";
/// Allowed default weights.
pub const WEIGHT_RANGE: (i64, i64) = (1, 100_000);
/// Allowed sync intervals.
pub const SYNC_RANGE: (i64, i64) = (5, 1440);
/// Longest pick-up phone.
pub const PHONE_MAX: usize = 30;

/// Whether a stored flag is on (anything but blank and `0`).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
pub fn is_on(value: Option<&str>) -> bool {
    value.map(str::trim).is_some_and(|v| !v.is_empty() && v != "0")
}

/// A positive whole number from `value`, else `default` (blank, not a number, ≤ 0).
fn positive(value: Option<&str>, default: u32) -> u32 {
    value
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(default)
}

/// Default unit weight of a store.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn default_weight_grams(value: Option<&str>) -> u32 {
    positive(value, DEFAULT_WEIGHT_GRAMS)
}

/// Sync interval of a store, in minutes.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub fn sync_interval_minutes(value: Option<&str>) -> u32 {
    positive(value, DEFAULT_SYNC_MINUTES)
}

/// The pick-up address built from the store values (`read(key)` = store row, else GLOBAL), every value trimmed,
/// country upper case defaulting to `VN`, with the catalogue codes of `shipping_origin_meta`.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
pub fn origin(read: impl Fn(&str) -> Option<String>, codes: AddressCodes) -> ShippingAddress {
    let value = |key: &str| read(key).map(|v| v.trim().to_string()).unwrap_or_default();
    let country = value(ORIGIN_COUNTRY);
    let country = if country.is_empty() || country == "0" {
        DEFAULT_COUNTRY.to_string()
    } else {
        country.to_ascii_uppercase()
    };
    ShippingAddress {
        name: value(ORIGIN_NAME),
        phone: value(ORIGIN_PHONE),
        country,
        province: value(ORIGIN_PROVINCE),
        district: value(ORIGIN_DISTRICT),
        ward: value(ORIGIN_WARD),
        line1: value(ORIGIN_ADDRESS),
        codes,
        ..ShippingAddress::default()
    }
}

/// Problem of a submitted setting (translation key of the message), checked when the shipping tab is saved.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
pub fn check(key: &str, value: &str) -> Option<&'static str> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let in_range = |(min, max): (i64, i64)| value.parse::<i64>().is_ok_and(|n| (min..=max).contains(&n));
    match key {
        DEFAULT_WEIGHT if !in_range(WEIGHT_RANGE) => Some("admin.shipping.invalid_default_weight"),
        SYNC_INTERVAL if !in_range(SYNC_RANGE) => Some("admin.shipping.invalid_sync_interval"),
        ORIGIN_COUNTRY if value.len() != 2 || !value.chars().all(|c| c.is_ascii_alphabetic()) => {
            Some("admin.shipping.invalid_country")
        }
        ORIGIN_PHONE if value.chars().count() > PHONE_MAX => Some("admin.shipping.invalid_phone"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn defaults_apply_to_blank_and_invalid_values() {
        assert_eq!(default_weight_grams(None), 500);
        assert_eq!(default_weight_grams(Some(" ")), 500);
        assert_eq!(default_weight_grams(Some("0")), 500);
        assert_eq!(default_weight_grams(Some("750")), 750);
        assert_eq!(sync_interval_minutes(Some("abc")), 30);
        assert!(is_on(Some("1")) && !is_on(Some("0")) && !is_on(None) && !is_on(Some("")));
    }

    #[test]
    fn origin_is_trimmed_and_defaults_to_vietnam() {
        let values = BTreeMap::from([
            (ORIGIN_NAME, " Shop A "),
            (ORIGIN_COUNTRY, "jp"),
            (ORIGIN_ADDRESS, "1 Lê Lợi"),
        ]);
        let read = |k: &str| values.get(k).map(|v| (*v).to_string());
        let address = origin(read, AddressCodes::default());
        assert_eq!(address.name, "Shop A");
        assert_eq!(address.country, "JP");
        assert_eq!(address.line1, "1 Lê Lợi");
        assert_eq!(origin(|_| None, AddressCodes::default()).country, "VN");
    }

    #[test]
    fn save_limits_follow_php() {
        assert_eq!(
            check(DEFAULT_WEIGHT, "0"),
            Some("admin.shipping.invalid_default_weight")
        );
        assert_eq!(check(DEFAULT_WEIGHT, "100000"), None);
        assert_eq!(check(SYNC_INTERVAL, "4"), Some("admin.shipping.invalid_sync_interval"));
        assert_eq!(check(SYNC_INTERVAL, "1440"), None);
        assert_eq!(check(ORIGIN_COUNTRY, "VNM"), Some("admin.shipping.invalid_country"));
        assert_eq!(
            check(ORIGIN_PHONE, &"9".repeat(31)),
            Some("admin.shipping.invalid_phone")
        );
        assert_eq!(check(DEFAULT_WEIGHT, ""), None);
    }
}
