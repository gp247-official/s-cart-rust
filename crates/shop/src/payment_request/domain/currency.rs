//! Currencies of payment requests (S-Cart PHP `PaymentCurrency`): the shop's currency list when it has one, any
//! three-letter code otherwise; amounts rounded half away from zero to the currency precision, compared exactly.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-generic-money-request
// @aidlc-adr ADR-payment-request-module-and-money

use std::collections::BTreeMap;

use gp247_core::kernel::money::round_half_away;
use laravel::numeric::Decimal;

/// Precision used when the shop lists no currencies (as PHP).
pub const DEFAULT_PRECISION: u32 = 2;
/// Most decimals the amount columns (`numeric(15,2)`) keep.
pub const STORED_PRECISION: u32 = 2;
/// Largest amount the columns keep.
pub const MAX_AMOUNT: &str = "9999999999999.99";

/// The currencies requests may use, with their precision.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurrencyCatalog {
    /// Upper-case code → precision; empty means "no list" (any ISO code, precision 2).
    codes: BTreeMap<String, u32>,
}

impl CurrencyCatalog {
    /// A catalog of `(code, precision)` pairs; an empty list accepts any three-letter code.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn new<I, S>(codes: I) -> Self
    where
        I: IntoIterator<Item = (S, u32)>,
        S: AsRef<str>,
    {
        Self {
            codes: codes
                .into_iter()
                .map(|(code, precision)| (normalize_code(code.as_ref()), precision))
                .collect(),
        }
    }

    /// Whether requests may use `code` (known and storable at its precision).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn accepts(&self, code: &str) -> bool {
        let code = normalize_code(code);
        if self.codes.is_empty() {
            return code.len() == 3 && code.chars().all(|c| c.is_ascii_uppercase());
        }
        self.codes
            .get(&code)
            .is_some_and(|precision| *precision <= STORED_PRECISION)
    }

    /// Precision of `code` (2 when unknown).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn precision(&self, code: &str) -> u32 {
        self.codes
            .get(&normalize_code(code))
            .copied()
            .unwrap_or(DEFAULT_PRECISION)
    }

    /// The catalog with `code` accepted at `precision` too (a currency of an existing request that the shop no longer
    /// lists keeps working on that request).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    #[must_use]
    pub fn with_code(mut self, code: &str, precision: u32) -> Self {
        self.codes.insert(normalize_code(code), precision);
        self
    }

    /// Codes of the list, sorted (empty when the shop lists none).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn codes(&self) -> impl Iterator<Item = &str> {
        self.codes.keys().map(String::as_str)
    }
}

/// `code` trimmed and upper-cased.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn normalize_code(code: &str) -> String {
    code.trim().to_ascii_uppercase()
}

/// `amount` rounded half away from zero to `precision` decimals.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn round_amount(amount: &Decimal, precision: u32) -> Decimal {
    round_half_away(amount, precision)
}

/// `amount` in minor units (`12.50` at precision 2 → `1250`), for idempotency keys.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn minor_units(amount: &Decimal, precision: u32) -> String {
    let factor = Decimal::from(10_i64.pow(precision.min(STORED_PRECISION + 4)));
    round_half_away(&(amount * &factor), 0).to_string()
}

/// The largest amount the columns keep.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn max_amount() -> Decimal {
    MAX_AMOUNT.parse().unwrap_or_else(|_| Decimal::from(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    #[test]
    fn without_a_list_any_three_letter_code_is_accepted_at_precision_two() {
        let none = CurrencyCatalog::default();
        assert!(none.accepts(" usd "));
        assert!(!none.accepts("US"));
        assert!(!none.accepts("U5D"));
        assert_eq!(none.precision("XYZ"), 2);
    }

    #[test]
    fn with_a_list_only_listed_codes_storable_at_their_precision_are_accepted() {
        let list = CurrencyCatalog::new([("vnd", 0), ("USD", 2), ("BHD", 3)]);
        assert!(list.accepts("VND"));
        assert!(!list.accepts("EUR"));
        assert!(!list.accepts("BHD"));
        assert_eq!(list.precision("vnd"), 0);
        assert_eq!(list.codes().collect::<Vec<_>>(), vec!["BHD", "USD", "VND"]);
    }

    #[test]
    fn amounts_round_half_away_and_convert_to_minor_units() {
        assert_eq!(round_amount(&d("0.125"), 2), d("0.13"));
        assert_eq!(round_amount(&d("1500.5"), 0), d("1501"));
        assert_eq!(minor_units(&d("12.5"), 2), "1250");
        assert_eq!(minor_units(&d("150000"), 0), "150000");
        assert_eq!(max_amount(), d("9999999999999.99"));
    }
}
