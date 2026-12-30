//! Shown / required switches of the address fields (`customer_<field>`, `customer_<field>_required`): the single
//! source of which fields a form shows; the mapping only decides where values come from.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-unified-field-rules
// @aidlc-story US-shop-address-field-mapping

use std::collections::BTreeMap;

use super::field::{Context, FIELD_ORDER};

/// Shown / required state of one field.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Switch {
    /// Shown.
    pub show: bool,
    /// Required (never without `show`).
    pub required: bool,
}

/// Configuration key of the switch of `field`.
pub fn show_key(field: &str) -> String {
    format!("customer_{field}")
}

/// Configuration key of the required switch of `field`.
pub fn required_key(field: &str) -> String {
    format!("customer_{field}_required")
}

/// Value a store without the key gets — the S-Cart PHP install seed (`DataShopInitializeSeeder`,
/// `install_shop_shipping`): address lines 1–2 on, line 1 required, everything else off.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
pub fn seeded_default(key: &str) -> &'static str {
    match key {
        "customer_address1" | "customer_address1_required" | "customer_address2" => "1",
        _ => "0",
    }
}

/// Truth of a stored switch the way PHP casts it: empty and `"0"` are off.
pub fn truthy(value: &str) -> bool {
    !(value.is_empty() || value == "0")
}

/// Switches of every address field for `context`; `lookup` answers a configuration key for the store (store row,
/// then GLOBAL), `None` when the shop has no such row.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
pub fn switches(lookup: impl Fn(&str) -> Option<String>, context: Context) -> BTreeMap<&'static str, Switch> {
    let read = |key: String| truthy(&lookup(&key).unwrap_or_else(|| seeded_default(&key).to_string()));
    FIELD_ORDER
        .into_iter()
        .map(|name| {
            let mut show = read(show_key(name));
            let mut required = read(required_key(name));
            if name == "address1" {
                show = show || context.always_shows_address1();
                // WHY: an address-book entry without its main line is not an address.
                required = required || context == Context::AddressBook;
            }
            (
                name,
                Switch {
                    show,
                    required: show && required,
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_keys_fall_back_to_the_php_install_seed() {
        let all = switches(|_| None, Context::Checkout);
        assert_eq!(
            all["address1"],
            Switch {
                show: true,
                required: true
            }
        );
        assert_eq!(
            all["address2"],
            Switch {
                show: true,
                required: false
            }
        );
        for off in ["city", "district", "ward", "address3", "country", "postcode"] {
            assert_eq!(all[off], Switch::default(), "{off}");
        }
    }

    #[test]
    fn required_needs_shown_and_address1_follows_the_context() {
        let stored = |key: &str| match key {
            "customer_city_required" | "customer_address1" => Some("0".to_string()),
            "customer_ward" | "customer_ward_required" => Some("1".to_string()),
            _ => None,
        };
        let checkout = switches(stored, Context::Checkout);
        assert_eq!(checkout["city"], Switch::default());
        assert_eq!(
            checkout["ward"],
            Switch {
                show: true,
                required: true
            }
        );
        assert_eq!(checkout["address1"], Switch::default());
        let book = switches(stored, Context::AddressBook);
        assert_eq!(
            book["address1"],
            Switch {
                show: true,
                required: true
            }
        );
        let admin = switches(stored, Context::AdminCustomer);
        assert_eq!(
            admin["address1"],
            Switch {
                show: true,
                required: true
            }
        ); // required seed default
    }

    #[test]
    fn truth_follows_php_casting() {
        assert!(!truthy(""));
        assert!(!truthy("0"));
        assert!(truthy("1"));
        assert!(truthy("yes"));
    }
}
