//! The one source of shipping conditions on the shop side (S-Cart PHP `ShippingSettings::readiness`): shipping on,
//! province and ward fields of customer addresses on, a complete pick-up address, a carrier on for the store. The
//! shipping tab and every carrier's settings screen show these checks; checkout does not run them.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-readiness-check
// @aidlc-adr ADR-shop-shipping-settings-tab-and-origin

use serde::Serialize;

use super::settings::{ORIGIN_ADDRESS, ORIGIN_PHONE, ORIGIN_PROVINCE, USE_SHIPPING, is_on};

/// Outcome of a check.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    /// Passed.
    Ok,
    /// Works with a limitation (a carrier with its own pick-up address may lower `origin` to this).
    Warning,
    /// Shipping will not work.
    Error,
}

/// Where a failed check is fixed.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fix {
    /// The shipping tab of the configuration hub.
    ShippingTab,
    /// The customer tab (customer address fields).
    CustomerTab,
    /// The extensions screen (plugins).
    Plugins,
}

impl Fix {
    /// Translation key of the link label.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::ShippingTab => "admin.shipping.fix_shipping_tab",
            Self::CustomerTab => "admin.shipping.fix_customer_tab",
            Self::Plugins => "admin.shipping.fix_plugins",
        }
    }
}

/// One check.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// Stable key (`shipping_enabled`, `customer_city`, `customer_ward`, `origin`, `provider_enabled`).
    pub key: &'static str,
    /// Outcome.
    pub state: CheckState,
    /// Translation key of the message (the failure text, or the passed text).
    pub message_key: &'static str,
    /// Where to fix a failure.
    pub fix: Option<Fix>,
}

/// Which carriers run for the store.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderFact {
    /// Any carrier: whether at least one runs.
    Any(bool),
    /// One named carrier: whether it runs.
    Named(bool),
}

/// The five checks in their fixed order; `value(key)` reads the store value (overrides, else store row, else
/// GLOBAL), trimmed.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
pub fn checks(value: impl Fn(&str) -> Option<String>, providers: ProviderFact) -> Vec<Check> {
    let on = |key: &str| is_on(value(key).as_deref());
    let blank = |key: &str| value(key).is_none_or(|v| v.trim().is_empty());
    let check = |key, failed: bool, warn, ready, fix| Check {
        key,
        state: if failed { CheckState::Error } else { CheckState::Ok },
        message_key: if failed { warn } else { ready },
        fix: failed.then_some(fix),
    };
    let (provider_failed, provider_warn, provider_ready) = match providers {
        ProviderFact::Any(running) => (
            !running,
            "admin.shipping.warn_no_provider",
            "admin.shipping.ready_any_provider",
        ),
        ProviderFact::Named(running) => (
            !running,
            "admin.shipping.warn_provider_off",
            "admin.shipping.ready_provider",
        ),
    };
    vec![
        check(
            "shipping_enabled",
            !on(USE_SHIPPING),
            "admin.shipping.warn_shipping_off",
            "admin.shipping.ready_shipping_on",
            Fix::ShippingTab,
        ),
        check(
            "customer_city",
            !on("customer_city"),
            "admin.shipping.warn_city",
            "admin.shipping.ready_city",
            Fix::CustomerTab,
        ),
        check(
            "customer_ward",
            !on("customer_ward") && !on("customer_district"),
            "admin.shipping.warn_ward",
            "admin.shipping.ready_ward",
            Fix::CustomerTab,
        ),
        check(
            "origin",
            blank(ORIGIN_PROVINCE) || blank(ORIGIN_ADDRESS) || blank(ORIGIN_PHONE),
            "admin.shipping.warn_origin",
            "admin.shipping.ready_origin",
            Fix::ShippingTab,
        ),
        check(
            "provider_enabled",
            provider_failed,
            provider_warn,
            provider_ready,
            Fix::Plugins,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn run(values: &[(&str, &str)], providers: ProviderFact) -> Vec<Check> {
        let map: BTreeMap<String, String> = values.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        checks(|k| map.get(k).cloned(), providers)
    }

    #[test]
    fn an_empty_store_fails_every_check_in_order() {
        let result = run(&[], ProviderFact::Any(false));
        let keys: Vec<&str> = result.iter().map(|c| c.key).collect();
        assert_eq!(
            keys,
            [
                "shipping_enabled",
                "customer_city",
                "customer_ward",
                "origin",
                "provider_enabled"
            ]
        );
        assert!(result.iter().all(|c| c.state == CheckState::Error && c.fix.is_some()));
        assert_eq!(result[4].message_key, "admin.shipping.warn_no_provider");
    }

    #[test]
    fn a_ready_store_passes_and_district_counts_for_ward() {
        let result = run(
            &[
                ("use_shipping", "1"),
                ("customer_city", "1"),
                ("customer_district", "1"),
                ("shipping_origin_province", "Hà Nội"),
                ("shipping_origin_address", "1 Tràng Tiền"),
                ("shipping_origin_phone", "0901"),
            ],
            ProviderFact::Named(true),
        );
        assert!(
            result.iter().all(|c| c.state == CheckState::Ok && c.fix.is_none()),
            "{result:?}"
        );
        assert_eq!(result[4].message_key, "admin.shipping.ready_provider");
    }

    #[test]
    fn a_blank_pick_up_phone_fails_origin() {
        let result = run(
            &[
                ("shipping_origin_province", "HN"),
                ("shipping_origin_address", "x"),
                ("shipping_origin_phone", " "),
            ],
            ProviderFact::Any(true),
        );
        assert_eq!(result[3].state, CheckState::Error);
        assert_eq!(Fix::Plugins.label_key(), "admin.shipping.fix_plugins");
    }
}
