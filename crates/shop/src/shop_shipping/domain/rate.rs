//! Rates seen by the shopper: the limits of a carrier's answer (contract `shipping_v1`, every carrier), the rate id,
//! the one-time currency conversion (carrier → base → display) and the snapshot of the chosen rate that becomes the
//! order's shipping price (S-Cart PHP `RateService::convert`, `RateSnapshot`, `ShippingCheckout::resolveForTotals`;
//! vector `shop-shipping_conversion`).
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-checkout-rates
// @aidlc-story US-shop-shipping-rate-snapshot
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-adr ADR-shop-shipping-rate-quote-and-snapshot
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

use gp247_core::kernel::money::round_half_away;
use laravel::numeric::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

use crate::shop_shipping::contract::{Money, RateError, RateResult, ShippingRate};
use crate::shop_shipping::domain::tracking::{cut_chars, is_storable};

/// How long a quote stays valid when the carrier does not say, in seconds.
pub const DEFAULT_QUOTE_TTL_SECONDS: i64 = 1800;

/// Longest time a quote stays valid, whatever the carrier says, in seconds.
pub const MAX_QUOTE_TTL_SECONDS: i64 = 86_400;

/// Most rates kept from one answer of a carrier.
pub const MAX_RATES: usize = 20;

/// Most problems kept from one answer of a carrier.
pub const MAX_RATE_ERRORS: usize = 5;

/// Longest title of a rate, in characters.
pub const TITLE_MAX: usize = 120;

/// Longest text of a problem, in characters.
pub const RATE_ERROR_MESSAGE_MAX: usize = 200;

/// Longest delivery time shown, in days.
pub const ETA_DAYS_MAX: u32 = 365;

/// Smallest carrier amount with more than 13 integer digits.
const AMOUNT_TOO_LARGE: i64 = 10_000_000_000_000;

/// Most decimals of a carrier amount.
const AMOUNT_DECIMALS_MAX: i64 = 4;

/// Decimal places of the stored base amount.
pub const BASE_AMOUNT_PLACES: u32 = 6;

/// Longest service code: letters, digits, `_` and `-` only.
pub const SERVICE_CODE_MAX: usize = 64;

/// `answer` cut to the limits of the contract: the first rates and problems, titles and texts shortened, a delivery
/// time that cannot be right hidden. Codes and amounts are not touched: [`check_rate`] refuses the wrong ones.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-external-adapter
pub fn within_limits(answer: &RateResult) -> RateResult {
    let rates = answer.rates.iter().take(MAX_RATES).map(|rate| {
        let believable = eta_is_believable(rate.eta_min_days, rate.eta_max_days);
        ShippingRate {
            title: cut_chars(&rate.title, TITLE_MAX),
            eta_min_days: rate.eta_min_days.filter(|_| believable),
            eta_max_days: rate.eta_max_days.filter(|_| believable),
            ..rate.clone()
        }
    });
    let errors = answer.errors.iter().take(MAX_RATE_ERRORS).map(|error| RateError {
        code: error.code.clone(),
        message: cut_chars(&error.message, RATE_ERROR_MESSAGE_MAX),
    });
    RateResult {
        rates: rates.collect(),
        errors: errors.collect(),
    }
}

/// Whether a delivery time can be shown: within a year, earliest not after latest.
fn eta_is_believable(min: Option<u32>, max: Option<u32>) -> bool {
    let in_order = min.zip(max).is_none_or(|(min, max)| min <= max);
    in_order && min.max(max).is_none_or(|days| days <= ETA_DAYS_MAX)
}

/// Whether `code` is a service code of the contract (empty for a carrier with a single service).
fn is_service_code(code: &str) -> bool {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
    code.len() <= SERVICE_CODE_MAX && code.bytes().all(allowed)
}

/// Id of a rate: the provider id, or `provider:service` when the provider returned several rates.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
pub fn rate_id(plugin_key: &str, service_code: &str, multi: bool) -> String {
    if multi && !service_code.is_empty() {
        format!("{plugin_key}:{service_code}")
    } else {
        plugin_key.to_string()
    }
}

/// A carrier amount in the shop's base and display currencies.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    /// Base amount, rounded to 6 places.
    pub base: Decimal,
    /// Display amount, rounded to the display precision (half away from zero).
    pub display: Decimal,
}

/// Converts `amount` once: `base = amount / carrier_rate`, `display = round(base × display_rate, precision)` from the
/// unrounded base. `None` when the carrier currency is unknown to the shop or its rate is not positive.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
pub fn convert(
    amount: &Money,
    carrier_rate: Option<&Decimal>,
    display_rate: &Decimal,
    precision: u32,
) -> Option<Converted> {
    let zero = Decimal::from(0);
    let carrier_rate = carrier_rate.filter(|r| **r > zero)?;
    let display_rate = if *display_rate > zero {
        display_rate.clone()
    } else {
        Decimal::from(1)
    };
    let base = &amount.amount / carrier_rate;
    let display = round_half_away(&(&base * &display_rate), precision);
    Some(Converted {
        base: round_half_away(&base, BASE_AMOUNT_PLACES).normalized(),
        display: display.normalized(),
    })
}

/// Why a rate cannot be offered.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateProblem {
    /// The carrier's amount is negative.
    Negative,
    /// The carrier's amount has more than 13 integer digits, or what the order would charge does not fit its column.
    TooLarge,
    /// The carrier's amount has more than 4 decimals.
    TooPrecise,
    /// The service code is too long or has characters other than letters, digits, `_` and `-`.
    ServiceCode,
}

/// Checks that the amount and service code of `rate` respect the contract and that an order can charge and store it
/// converted as `converted`; zero is a valid price.
///
/// # Errors
///
/// The [`RateProblem`].
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
pub fn check_rate(rate: &ShippingRate, converted: &Converted) -> Result<(), RateProblem> {
    // WHY the carrier's own amount: a small negative one rounds to zero once converted.
    let amount = &rate.amount.amount;
    if *amount < Decimal::from(0) {
        Err(RateProblem::Negative)
    } else if *amount >= Decimal::from(AMOUNT_TOO_LARGE) || !is_storable(&converted.display) {
        Err(RateProblem::TooLarge)
    } else if amount.normalized().fractional_digit_count() > AMOUNT_DECIMALS_MAX {
        Err(RateProblem::TooPrecise)
    } else if !is_service_code(&rate.service_code) {
        Err(RateProblem::ServiceCode)
    } else {
        Ok(())
    }
}

/// The chosen rate, frozen: what the shopper saw is what the order charges (15 fields, as S-Cart PHP stores them).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateSnapshot {
    /// Rate id.
    pub rate_id: String,
    /// Provider id (`shipping_method` of the order).
    pub plugin_key: String,
    /// Service code (`shipping_service` of the order).
    pub service_code: String,
    /// Title.
    pub title: String,
    /// Carrier amount and currency.
    pub provider_amount: Money,
    /// Amount in the base currency.
    pub base_amount: Decimal,
    /// Amount in the display currency (the order's shipping line).
    pub display_amount: Decimal,
    /// Display currency.
    pub display_currency: String,
    /// Always false in S-Cart Rust (legacy `getInfo()` plugins are not supported); kept for the shared JSON shape.
    pub display_native: bool,
    /// Hash of the request it was quoted for.
    pub request_hash: String,
    /// Weight quoted, in grams.
    pub weight_grams: u64,
    /// Earliest delivery, in days.
    pub eta_min_days: Option<u32>,
    /// Latest delivery, in days.
    pub eta_max_days: Option<u32>,
    /// Unix second of the quote.
    pub quoted_at: i64,
    /// Unix second it expires.
    pub expires_at: i64,
}

/// Facts of a quote a snapshot is built from.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
#[derive(Debug, Clone, Copy)]
pub struct QuoteFacts<'a> {
    /// Provider id.
    pub plugin_key: &'a str,
    /// Whether the provider returned several rates.
    pub multi: bool,
    /// Display currency.
    pub display_currency: &'a str,
    /// Request hash.
    pub request_hash: &'a str,
    /// Weight of the request in grams.
    pub weight_grams: u64,
    /// Unix second now.
    pub now: i64,
}

impl RateSnapshot {
    /// Freezes `rate` converted as `converted`.
    pub fn build(rate: &ShippingRate, converted: Converted, facts: QuoteFacts<'_>) -> Self {
        Self {
            rate_id: rate_id(facts.plugin_key, &rate.service_code, facts.multi),
            plugin_key: facts.plugin_key.to_string(),
            service_code: rate.service_code.clone(),
            title: rate.title.clone(),
            provider_amount: rate.amount.clone(),
            base_amount: converted.base,
            display_amount: converted.display,
            display_currency: facts.display_currency.to_string(),
            display_native: false,
            request_hash: facts.request_hash.to_string(),
            weight_grams: facts.weight_grams,
            eta_min_days: rate.eta_min_days,
            eta_max_days: rate.eta_max_days,
            quoted_at: facts.now,
            expires_at: rate
                .expires_at
                .unwrap_or(facts.now + DEFAULT_QUOTE_TTL_SECONDS)
                .min(facts.now + MAX_QUOTE_TTL_SECONDS),
        }
    }

    /// Whether the quote is no longer valid at `now` (`now ≥ expires_at`).
    pub fn is_expired(&self, now: i64) -> bool {
        now >= self.expires_at
    }

    /// Whether it was quoted for the request whose hash is `hash`.
    pub fn matches(&self, hash: &str) -> bool {
        self.request_hash == hash
    }

    /// JSON stored in `gp247_shop_order.shipping_rate`: the 15 fields, amounts of base and display as JSON numbers
    /// like S-Cart PHP writes them.
    ///
    /// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
    pub fn to_order_json(&self) -> String {
        let mut value = serde_json::to_value(self).unwrap_or(Value::Null);
        if let Value::Object(map) = &mut value {
            map.insert("base_amount".into(), number(&self.base_amount));
            map.insert("display_amount".into(), number(&self.display_amount));
        }
        value.to_string()
    }

    /// Reads a snapshot from the session or an order column; anything malformed is `None`.
    pub fn from_json(raw: &str) -> Option<Self> {
        serde_json::from_str(raw).ok()
    }
}

/// A decimal as a JSON number without a trailing `.0` for whole values.
fn number(value: &Decimal) -> Value {
    if let Some(whole) = value.is_integer().then(|| value.to_i64()).flatten() {
        return Value::Number(Number::from(whole));
    }
    value
        .to_f64()
        .and_then(Number::from_f64)
        .map_or_else(|| Value::String(value.to_string()), Value::Number)
}

/// Where a chosen rate stands when the order is about to be placed.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotState {
    /// Quoted for this cart and address, still valid: use it.
    Valid,
    /// Cart or address changed: quote again (through the visit cache).
    Stale,
    /// Expired: quote again, fresh.
    Expired,
}

/// State of `snapshot` against the committed request hash (`None` when no address is committed yet) at `now`.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
pub fn snapshot_state(snapshot: &RateSnapshot, committed_hash: Option<&str>, now: i64) -> SnapshotState {
    if committed_hash.is_some_and(|hash| !snapshot.matches(hash)) {
        SnapshotState::Stale
    } else if snapshot.is_expired(now) {
        SnapshotState::Expired
    } else {
        SnapshotState::Valid
    }
}

/// The rate the order charges after quoting again: the fresh rate when the carrier answered with it; the old price when it
/// only expired and the carrier is `silent` (an outage keeps the shopper's price); nothing when the cart or address changed
/// and no rate came back, or the carrier no longer offers it — the order is refused rather than shipped for free or at the
/// price of a carrier the shop turned off.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
pub fn settle(
    state: SnapshotState,
    old: RateSnapshot,
    fresh: Option<RateSnapshot>,
    silent: bool,
) -> Option<RateSnapshot> {
    match (state, fresh) {
        (_, Some(fresh)) => Some(fresh),
        (SnapshotState::Stale, None) => None,
        (_, None) => silent.then_some(old),
    }
}

/// Sorts rates by display amount, cheapest first; equal amounts keep their order.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
pub fn sort_by_price(rates: &mut [RateSnapshot]) {
    rates.sort_by(|a, b| a.display_amount.cmp(&b.display_amount));
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    fn d(text: &str) -> Decimal {
        Decimal::from_str(text).unwrap()
    }

    fn rate(service: &str, amount: &str, expires_at: Option<i64>) -> ShippingRate {
        ShippingRate {
            service_code: service.into(),
            title: "Fast".into(),
            amount: Money::parse(amount, "VND"),
            eta_min_days: Some(1),
            eta_max_days: Some(2),
            expires_at,
            meta: Default::default(),
        }
    }

    fn snapshot(expires_at: Option<i64>) -> RateSnapshot {
        let converted = convert(&Money::parse("30000", "VND"), Some(&d("1")), &d("1"), 0).unwrap();
        RateSnapshot::build(
            &rate("road", "30000", expires_at),
            converted,
            QuoteFacts {
                plugin_key: "GHTK",
                multi: true,
                display_currency: "VND",
                request_hash: "h1",
                weight_grams: 600,
                now: 1000,
            },
        )
    }

    #[test]
    fn php_conversion_vector() {
        let doc: Value =
            serde_json::from_str(include_str!("../../../tests/vectors/shop-shipping_conversion.json")).unwrap();
        for case in doc["cases"].as_array().unwrap() {
            let (input, expected, name) = (&case["input"], &case["expected"], case["name"].as_str().unwrap());
            match case["kind"].as_str().unwrap() {
                "convert" => {
                    let rates = input["rates"].as_object().unwrap();
                    let money = Money::parse(input["amount"].as_str().unwrap(), input["currency"].as_str().unwrap());
                    let carrier = rates.get(&money.currency).map(|r| d(r.as_str().unwrap()));
                    let display = rates
                        .get(input["display_currency"].as_str().unwrap())
                        .map_or_else(|| d("1"), |r| d(r.as_str().unwrap()));
                    let precision = u32::try_from(input["display_precision"].as_u64().unwrap()).unwrap();
                    let got = convert(&money, carrier.as_ref(), &display, precision);
                    if expected["dropped"].as_bool().unwrap() {
                        assert!(got.is_none(), "{name}");
                    } else {
                        let got = got.unwrap_or_else(|| panic!("{name}: dropped"));
                        assert_eq!(
                            got.base,
                            d(expected["base_amount"].as_str().unwrap()).normalized(),
                            "{name}"
                        );
                        assert_eq!(
                            got.display,
                            d(expected["display_amount"].as_str().unwrap()).normalized(),
                            "{name}"
                        );
                    }
                }
                "rate_id" => assert_eq!(
                    rate_id(
                        input["plugin_key"].as_str().unwrap(),
                        input["service_code"].as_str().unwrap(),
                        input["multi"].as_bool().unwrap()
                    ),
                    expected["rate_id"].as_str().unwrap(),
                    "{name}"
                ),
                _ => {
                    let mut s = snapshot(None);
                    s.expires_at = input["expires_at"].as_i64().unwrap();
                    assert_eq!(
                        s.is_expired(input["now"].as_i64().unwrap()),
                        expected["expired"].as_bool().unwrap(),
                        "{name}"
                    );
                }
            }
        }
    }

    #[test]
    fn only_rates_an_order_can_charge_and_store_pass() {
        let check = |service: &str, amount: &str, display_rate: &str| {
            let mut rate = rate(service, "0", None);
            rate.amount.amount = d(amount);
            let converted = convert(&rate.amount, Some(&d("1")), &d(display_rate), 2).unwrap();
            check_rate(&rate, &converted)
        };
        assert_eq!(check("road", "0", "1"), Ok(()), "free delivery");
        assert_eq!(check("road", "9999999999999.99", "1"), Ok(()));
        assert_eq!(check("road", "10000000000000", "1"), Err(RateProblem::TooLarge));
        assert_eq!(
            check("road", "10000000000000", "0.5"),
            Err(RateProblem::TooLarge),
            "the carrier's own amount has at most 13 integer digits"
        );
        assert_eq!(
            check("road", "9999999999999", "2"),
            Err(RateProblem::TooLarge),
            "the charged amount counts too"
        );
        assert_eq!(check("road", "9999999999999.9999", "0.5"), Ok(()));
        assert_eq!(check("road", "1.00010", "1"), Ok(()), "trailing zeros do not count");
        assert_eq!(check("road", "1.00001", "1"), Err(RateProblem::TooPrecise));
        assert_eq!(check("road", "-0.001", "1"), Err(RateProblem::Negative));
        assert_eq!(check("", "1", "1"), Ok(()), "a carrier with a single service");
        assert_eq!(check(&"aZ09_-xy".repeat(8), "1", "1"), Ok(()));
        for code in ["a".repeat(65), "đ".into(), "a b".into(), "a:b".into(), "a\0".into()] {
            assert_eq!(check(&code, "1", "1"), Err(RateProblem::ServiceCode), "{code:?}");
        }
    }

    #[test]
    fn an_answer_within_the_limits_is_left_alone() {
        let answer = RateResult {
            rates: vec![rate("road", "1", None); MAX_RATES],
            errors: vec![
                RateError {
                    code: "origin_missing".into(),
                    message: "đ".repeat(RATE_ERROR_MESSAGE_MAX),
                };
                MAX_RATE_ERRORS
            ],
        };
        assert_eq!(within_limits(&answer), answer);
    }

    #[test]
    fn delivery_times_are_shown_only_when_believable() {
        for (min, max, shown) in [
            (None, None, true),
            (Some(3), None, true),
            (None, Some(365), true),
            (Some(2), Some(2), true),
            (Some(3), Some(2), false),
            (Some(366), None, false),
            (None, Some(366), false),
        ] {
            assert_eq!(eta_is_believable(min, max), shown, "{min:?}–{max:?}");
        }
    }

    #[test]
    fn a_snapshot_defaults_to_thirty_minutes_and_keeps_the_carrier_amount() {
        let s = snapshot(None);
        assert_eq!(s.rate_id, "GHTK:road");
        assert_eq!(s.expires_at, 1000 + DEFAULT_QUOTE_TTL_SECONDS);
        assert_eq!(snapshot(Some(0)).expires_at, 0, "a carrier expiry of 0 is honoured");
        assert_eq!(snapshot(Some(1000 + 86_400)).expires_at, 87_400);
        assert_eq!(
            snapshot(Some(1000 + 86_401)).expires_at,
            87_400,
            "never more than a day"
        );
        assert_eq!(s.provider_amount, Money::parse("30000", "VND"));
    }

    #[test]
    fn the_order_json_has_fifteen_fields_and_plain_numbers() {
        let json = snapshot(None).to_order_json();
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 15);
        assert!(json.contains("\"display_amount\":30000"), "{json}");
        assert!(json.contains("\"provider_amount\":{\"amount\":\"30000\""), "{json}");
        assert_eq!(RateSnapshot::from_json(&json), Some(snapshot(None)));
        let mut fraction = snapshot(None);
        fraction.display_amount = d("1.2");
        assert!(fraction.to_order_json().contains("\"display_amount\":1.2"));
    }

    #[test]
    fn states_follow_hash_then_expiry() {
        let s = snapshot(Some(2000));
        assert_eq!(snapshot_state(&s, Some("h1"), 1999), SnapshotState::Valid);
        assert_eq!(snapshot_state(&s, None, 1999), SnapshotState::Valid);
        assert_eq!(snapshot_state(&s, Some("h2"), 1999), SnapshotState::Stale);
        assert_eq!(snapshot_state(&s, Some("h1"), 2000), SnapshotState::Expired);
    }

    #[test]
    fn settling_keeps_the_old_price_only_when_merely_expired() {
        let old = snapshot(Some(2000));
        let mut fresh = old.clone();
        fresh.display_amount = d("35000");
        assert_eq!(
            settle(SnapshotState::Expired, old.clone(), Some(fresh.clone()), false),
            Some(fresh)
        );
        assert_eq!(
            settle(SnapshotState::Expired, old.clone(), None, true),
            Some(old.clone())
        );
        assert_eq!(
            settle(SnapshotState::Expired, old.clone(), None, false),
            None,
            "no longer offered"
        );
        assert_eq!(settle(SnapshotState::Stale, old, None, true), None);
    }

    #[test]
    fn sorting_is_cheapest_first_and_stable() {
        let mut a = snapshot(None);
        a.rate_id = "a".into();
        let mut b = a.clone();
        b.rate_id = "b".into();
        let mut c = a.clone();
        c.rate_id = "c".into();
        c.display_amount = d("10");
        let mut rates = vec![a, b, c];
        sort_by_price(&mut rates);
        let ids: Vec<&str> = rates.iter().map(|r| r.rate_id.as_str()).collect();
        assert_eq!(ids, ["c", "a", "b"]);
    }
}
