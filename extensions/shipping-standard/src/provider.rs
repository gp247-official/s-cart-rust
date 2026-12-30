//! The flat-rate provider: one rate in the base currency, the store fee or zero from the free-shipping threshold
//! (S-Cart PHP `StandardShippingProvider::rates`; vector `shipping-standard_rates`).
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-adr ADR-shop-shipping-bundled-standard-provider

use gp247_shop::compat_foundation::application::currency::base_currency_code;
use gp247_shop::shipping::{
    Money, ProviderError, ProviderFuture, RateRequest, RateResult, ShippingProvider, ShippingRate,
};
use laravel::numeric::Decimal;

use crate::config::{Settings, settings};

/// Title shown to shoppers.
pub const TITLE: &str = "Standard shipping";

/// The fee for a cart worth `declared` (in `declared_currency`) when the base currency is `base`: zero from the
/// threshold (a threshold of zero makes shipping always free); a value in another currency counts as zero.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub fn quote(settings: &Settings, declared: &Money, base: &str) -> Money {
    let declared = if declared.currency.eq_ignore_ascii_case(base) {
        declared.amount.clone()
    } else {
        Decimal::from(0)
    };
    if declared >= settings.shipping_free {
        Money::zero(base)
    } else {
        Money::new(settings.fee.clone(), base)
    }
}

/// Flat-rate shipping.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
#[derive(Debug, Clone, Copy, Default)]
pub struct StandardShipping;

impl ShippingProvider for StandardShipping {
    fn rates<'a>(&'a self, request: &'a RateRequest) -> ProviderFuture<'a, RateResult> {
        Box::pin(async move {
            let failed = |_| ProviderError::new("unavailable", "settings could not be read");
            let current = settings(&request.store_id).await.map_err(failed)?;
            let base = base_currency_code().await.map_err(failed)?.unwrap_or_default();
            if base.is_empty() {
                return Err(ProviderError::new("unavailable", "the shop has no base currency"));
            }
            Ok(RateResult {
                rates: vec![ShippingRate {
                    service_code: String::new(),
                    title: TITLE.to_string(),
                    amount: quote(&current, &request.declared_value, &base),
                    eta_min_days: None,
                    eta_max_days: None,
                    expires_at: None,
                    meta: Default::default(),
                }],
                errors: Vec::new(),
            })
        })
    }

    fn settings_path(&self) -> Option<&str> {
        Some(crate::config::ADMIN_PATH)
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    fn d(text: &str) -> Decimal {
        Decimal::from_str(text).unwrap()
    }

    #[test]
    fn php_rates_vector() {
        let doc: serde_json::Value =
            serde_json::from_str(include_str!("../tests/vectors/shipping-standard_rates.json")).unwrap();
        for case in doc["cases"].as_array().unwrap() {
            let (input, expected) = (&case["input"], &case["expected"]);
            let settings = Settings {
                fee: d(input["fee"].as_str().unwrap()),
                shipping_free: d(input["shipping_free"].as_str().unwrap()),
            };
            let declared = Money::parse(
                input["declared_value"].as_str().unwrap(),
                input["declared_currency"].as_str().unwrap(),
            );
            let got = quote(&settings, &declared, input["base_currency"].as_str().unwrap());
            assert_eq!(got.amount, d(expected["amount"].as_str().unwrap()), "{}", case["name"]);
            assert_eq!(got.currency, expected["currency"].as_str().unwrap());
        }
    }
}
