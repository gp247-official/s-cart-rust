//! Money, currency codes, exchange rates, PHP-compatible rounding and price display
//! (ADR-compat-foundation-money-decimal-base-currency, ADR-compat-foundation-framework-first).
//!
//! Amounts are the framework's `laravel::numeric::Decimal`. Intermediate products (price × rate × quantity)
//! are never rounded; rounding happens only where S-Cart PHP rounds: on display (currency precision), for
//! line tax and discount shares (2 places), and when an amount is stored (2 places).
// @aidlc-unit compat-foundation
// @aidlc-adr ADR-compat-foundation-money-decimal-base-currency
// @aidlc-adr ADR-compat-foundation-framework-first
// @aidlc-story US-CMP-exchange-rate-precision
// @aidlc-story US-CMP-base-currency-explicit
// @aidlc-story US-compat-foundation-domain-port-verified

use std::fmt;
use std::str::FromStr;

use laravel::numeric::Decimal;
use serde::{Deserialize, Serialize};

use super::error::DomainError;

/// Largest absolute amount a `numeric(15,2)` column holds.
const MAX_STORED_AMOUNT: &str = "9999999999999.99";
/// Decimal places of stored money columns.
pub const STORED_AMOUNT_SCALE: u32 = 2;
/// Decimal places of `exchange_rate` columns (`numeric(16,6)`).
const RATE_SCALE: i64 = 6;
/// Largest exchange rate a `numeric(16,6)` column holds (10 integer digits).
const MAX_RATE: i64 = 9_999_999_999;
/// Largest display precision a currency may declare.
const MAX_PRECISION: u8 = 4;

/// Parses a decimal written in code; panics only on a malformed literal, which is a programming error.
fn literal(text: &str) -> Decimal {
    Decimal::from_str(text).expect("decimal literal")
}

/// Most decimals [`round_half_away`] keeps; more is never a money figure and would only cost memory.
const MAX_ROUND_PLACES: u32 = 64;

/// Rounds to `places` decimals (at most 64), halves away from zero, like PHP `round()` and `number_format()`
/// (vector `compat-foundation_currency-display`: `0.125` → `0.13`).
///
/// WHY a wrapper around `Decimal::round` (half away from zero since Laravel for Rust 0.4): the framework does not
/// bound the number of decimals, and a huge count only costs memory; callers also stay independent of the
/// framework's rounding mode, which a unit test pins.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
pub fn round_half_away(value: &Decimal, places: u32) -> Decimal {
    value.round(i64::from(places.min(MAX_ROUND_PLACES)))
}

/// Formats a number like PHP `number_format($value, $precision, $decimal, $thousands)` where the decimal
/// separator is `,` when the thousands separator is `.`, and `.` otherwise.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
pub fn format_number(value: &Decimal, precision: u8, thousands: &str) -> String {
    let rounded = round_half_away(value, u32::from(precision));
    let negative = rounded < Decimal::from(0);
    let digits = rounded.abs().with_scale(i64::from(precision)).to_string();
    let (integer, fraction) = digits.split_once('.').unwrap_or((digits.as_str(), ""));
    let mut grouped = String::with_capacity(integer.len() + integer.len() / 3 * thousands.len());
    for (index, digit) in integer.chars().enumerate() {
        if index > 0 && (integer.len() - index) % 3 == 0 {
            grouped.push_str(thousands);
        }
        grouped.push(digit);
    }
    let decimal = if thousands == "." { "," } else { "." };
    let sign = if negative { "-" } else { "" };
    if fraction.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}{decimal}{fraction}")
    }
}

/// ISO-4217 style currency code: three uppercase ASCII letters.
///
/// AI-DLC: unit compat-foundation · story US-CMP-jpy-default-currency
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CurrencyCode(String);

impl CurrencyCode {
    /// Parses a currency code (case-insensitive input, stored uppercase).
    ///
    /// Errors: [`DomainError::InvalidValue`] unless the value is three ASCII letters.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        let code = value.trim().to_ascii_uppercase();
        if code.len() != 3 || !code.chars().all(|c| c.is_ascii_uppercase()) {
            return Err(DomainError::invalid(
                "currency_code",
                "expected three letters, e.g. USD",
            ));
        }
        Ok(Self(code))
    }

    /// Code text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CurrencyCode {
    /// Writes the code.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for CurrencyCode {
    type Error = DomainError;

    /// Validates an owned string.
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<CurrencyCode> for String {
    /// Returns the code text.
    fn from(value: CurrencyCode) -> Self {
        value.0
    }
}

/// Rate converting one unit of the base currency into a currency; the base currency has rate 1.
///
/// AI-DLC: unit compat-foundation · story US-CMP-exchange-rate-precision
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "Decimal", into = "Decimal")]
pub struct ExchangeRate(Decimal);

impl ExchangeRate {
    /// Builds a rate.
    ///
    /// Errors: [`DomainError::InvalidValue`] when the rate is not positive, has more than 6 decimals or
    /// exceeds `numeric(16,6)`.
    pub fn new(value: Decimal) -> Result<Self, DomainError> {
        if value <= Decimal::from(0) {
            return Err(DomainError::invalid("exchange_rate", "must be positive"));
        }
        if value.normalized().fractional_digit_count() > RATE_SCALE {
            return Err(DomainError::invalid("exchange_rate", "at most 6 decimal places"));
        }
        if value > Decimal::from(MAX_RATE) {
            return Err(DomainError::invalid("exchange_rate", "too large for numeric(16,6)"));
        }
        Ok(Self(value))
    }

    /// Parses a decimal string such as `"0.000040"`.
    ///
    /// Errors: [`DomainError::InvalidValue`] when the text is not a decimal or breaks [`ExchangeRate::new`].
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        let decimal =
            Decimal::from_str(value.trim()).map_err(|_| DomainError::invalid("exchange_rate", "not a decimal"))?;
        Self::new(decimal)
    }

    /// The rate of the base currency.
    pub fn one() -> Self {
        Self(Decimal::from(1))
    }

    /// Underlying decimal.
    pub fn value(&self) -> &Decimal {
        &self.0
    }
}

impl TryFrom<Decimal> for ExchangeRate {
    type Error = DomainError;

    /// Validates a decimal.
    fn try_from(value: Decimal) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<ExchangeRate> for Decimal {
    /// Returns the decimal.
    fn from(value: ExchangeRate) -> Self {
        value.0
    }
}

/// Currency definition as configured in the shop (`shop_currency`).
///
/// AI-DLC: unit compat-foundation · story US-CMP-base-currency-explicit
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Currency {
    /// Currency code.
    pub code: CurrencyCode,
    /// Display name.
    pub name: String,
    /// Symbol shown with amounts.
    pub symbol: String,
    /// Number of decimals shown for this currency (0 for VND / JPY).
    pub precision: u8,
    /// Whether the symbol is written before the amount.
    pub symbol_first: bool,
    /// Thousands separator; the decimal separator is `,` when this is `.`, otherwise `.`.
    pub thousands: String,
    /// Rate from the base currency.
    pub exchange_rate: ExchangeRate,
    /// Whether this is the base currency (exactly one per site, rate 1).
    pub is_base: bool,
}

impl Currency {
    /// Validates the invariants of a single currency row.
    ///
    /// Errors: [`DomainError::InvalidValue`] when the precision is out of range or a base currency
    /// does not have rate 1.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.precision > MAX_PRECISION {
            return Err(DomainError::invalid("precision", "at most 4 decimals"));
        }
        if self.is_base && self.exchange_rate != ExchangeRate::one() {
            return Err(DomainError::invalid(
                "exchange_rate",
                "the base currency must have rate 1",
            ));
        }
        Ok(())
    }

    /// Converts a base-currency amount into this currency, unrounded (rounding happens on display or storage).
    ///
    /// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
    pub fn convert(&self, base_amount: &Decimal) -> Decimal {
        base_amount * self.exchange_rate.value()
    }

    /// Displays a base-currency amount in this currency, as S-Cart PHP `ShopCurrency::render` does: converted,
    /// rounded half away from zero to the currency precision, grouped, with the symbol before or after. With the
    /// symbol first, a negative amount shows the minus before the symbol.
    ///
    /// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
    pub fn display(&self, base_amount: &Decimal, space_between_symbol: bool) -> String {
        // WHY the converted value's sign is the base amount's: exchange rates are always positive.
        self.format_converted(&self.convert(base_amount), space_between_symbol)
    }

    /// Formats an amount already in this currency, as [`Currency::display`] does after converting: rounded half
    /// away from zero to the currency precision, grouped, with the symbol before or after (the minus before the
    /// symbol when it comes first).
    ///
    /// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
    pub fn format_converted(&self, amount: &Decimal, space_between_symbol: bool) -> String {
        let space = if space_between_symbol { " " } else { "" };
        let symbol = &self.symbol;
        if self.symbol_first {
            let digits = format_number(&amount.abs(), self.precision, &self.thousands);
            if *amount < Decimal::from(0) {
                format!("-{symbol}{space}{digits}")
            } else {
                format!("{symbol}{space}{digits}")
            }
        } else {
            format!(
                "{}{space}{symbol}",
                format_number(amount, self.precision, &self.thousands)
            )
        }
    }
}

/// Checks the site-wide invariant: exactly one base currency.
///
/// Errors: [`DomainError::Conflict`] when there is no base currency or more than one.
///
/// AI-DLC: unit compat-foundation · story US-CMP-base-currency-explicit
pub fn ensure_single_base(currencies: &[Currency]) -> Result<(), DomainError> {
    match currencies.iter().filter(|c| c.is_base).count() {
        1 => Ok(()),
        0 => Err(DomainError::Conflict("no base currency".into())),
        _ => Err(DomainError::Conflict("more than one base currency".into())),
    }
}

/// Amount of money in a given currency.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    /// Amount (decimal, never floating point).
    pub amount: Decimal,
    /// Currency of the amount.
    pub currency: CurrencyCode,
}

impl Money {
    /// Builds an amount that will be stored in a `numeric(15,2)` column of the base currency.
    ///
    /// Errors: [`DomainError::InvalidValue`] when the amount has more than 2 decimals or exceeds
    /// 13 integer digits.
    pub fn stored(amount: Decimal, currency: CurrencyCode) -> Result<Self, DomainError> {
        if amount.normalized().fractional_digit_count() > i64::from(STORED_AMOUNT_SCALE) {
            return Err(DomainError::invalid(
                "amount",
                "stored amounts have at most 2 decimal places",
            ));
        }
        if amount.abs() > literal(MAX_STORED_AMOUNT) {
            return Err(DomainError::invalid("amount", "too large for numeric(15,2)"));
        }
        Ok(Self { amount, currency })
    }

    /// Parses a decimal string (as sent in JSON by P2 services) into a stored amount.
    ///
    /// Errors: [`DomainError::InvalidValue`] for text that is not a decimal or breaks [`Money::stored`].
    pub fn parse_stored(amount: &str, currency: CurrencyCode) -> Result<Self, DomainError> {
        let decimal = Decimal::from_str(amount.trim()).map_err(|_| DomainError::invalid("amount", "not a decimal"))?;
        Self::stored(decimal, currency)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        literal(text)
    }

    fn usd() -> CurrencyCode {
        CurrencyCode::parse("USD").unwrap()
    }

    fn currency(code: &str, rate: &str, precision: u8, is_base: bool) -> Currency {
        Currency {
            code: CurrencyCode::parse(code).unwrap(),
            name: code.into(),
            symbol: code.into(),
            precision,
            symbol_first: true,
            thousands: ",".into(),
            exchange_rate: ExchangeRate::parse(rate).unwrap(),
            is_base,
        }
    }

    #[test]
    fn currency_codes_are_three_letters_uppercased() {
        assert_eq!(CurrencyCode::parse("jpy").unwrap().as_str(), "JPY");
        for bad in ["", "US", "USDT", "U$D", "12A"] {
            assert!(CurrencyCode::parse(bad).is_err(), "{bad:?} should be rejected");
        }
        assert_eq!(serde_json::to_string(&usd()).unwrap(), "\"USD\"");
        assert_eq!(usd().to_string(), String::from(usd()));
    }

    #[test]
    fn exchange_rates_keep_six_decimals_and_stay_positive() {
        assert_eq!(ExchangeRate::parse("0.000040").unwrap().value(), &d("0.000040"));
        assert!(ExchangeRate::parse("0.0000004").is_err());
        assert!(ExchangeRate::parse("0").is_err());
        assert!(ExchangeRate::parse("-1").is_err());
        assert!(ExchangeRate::parse("abc").is_err());
        assert!(ExchangeRate::parse("10000000000").is_err());
        assert_eq!(ExchangeRate::one().value(), &Decimal::from(1));
        let json = serde_json::to_string(&ExchangeRate::parse("150").unwrap()).unwrap();
        assert_eq!(json, "\"150\"");
        assert!(serde_json::from_str::<ExchangeRate>("\"0\"").is_err());
        assert_eq!(Decimal::from(ExchangeRate::parse("2.5").unwrap()), d("2.5"));
    }

    #[test]
    fn stored_amounts_fit_numeric_15_2() {
        assert!(Money::parse_stored("1250.00", usd()).is_ok());
        assert!(Money::parse_stored("-0.05", usd()).is_ok());
        assert!(Money::parse_stored("1.50000", usd()).is_ok());
        assert!(Money::parse_stored("9999999999999.99", usd()).is_ok());
        assert!(Money::parse_stored("10000000000000", usd()).is_err());
        assert!(Money::parse_stored("1.005", usd()).is_err());
        assert!(Money::parse_stored("1,5", usd()).is_err());
    }

    #[test]
    fn money_serializes_amount_as_a_decimal_string() {
        let money = Money::parse_stored("19.90", usd()).unwrap();
        let json = serde_json::to_value(&money).unwrap();
        assert_eq!(json["amount"], "19.90");
        assert_eq!(json["currency"], "USD");
    }

    #[test]
    fn base_currency_must_have_rate_one_and_be_unique() {
        assert!(currency("USD", "1", 2, true).validate().is_ok());
        assert!(currency("USD", "2", 2, true).validate().is_err());
        assert!(currency("KWD", "0.3", 5, false).validate().is_err());
        let set = [currency("USD", "1", 2, true), currency("JPY", "150", 0, false)];
        assert!(ensure_single_base(&set).is_ok());
        assert!(ensure_single_base(&set[1..]).is_err());
        let two = [currency("USD", "1", 2, true), currency("VND", "1", 0, true)];
        assert!(ensure_single_base(&two).is_err());
    }

    #[test]
    fn halves_round_away_from_zero_like_php_and_the_framework() {
        assert_eq!(round_half_away(&d("0.125"), 2), d("0.13"));
        assert_eq!(round_half_away(&d("-0.125"), 2), d("-0.13"));
        assert_eq!(round_half_away(&d("2.675"), 2), d("2.68"));
        assert_eq!(round_half_away(&d("0.5"), 0), d("1"));
        assert_eq!(round_half_away(&d("0.1249"), 2), d("0.12"));
        assert_eq!(round_half_away(&d("7"), 2).to_string(), "7.00");
        for (value, places) in [("0.125", 2), ("-0.125", 2), ("2.675", 2), ("0.5", 0), ("-2.5", 0)] {
            assert_eq!(
                d(value).round(i64::from(places)),
                round_half_away(&d(value), places),
                "framework rounds {value} like PHP"
            );
        }
    }

    #[test]
    fn rounding_to_many_places_never_overflows() {
        let third = Decimal::from(1) / Decimal::from(3);
        assert_eq!(round_half_away(&third, 40).to_string(), format!("0.{}", "3".repeat(40)));
        assert_eq!(round_half_away(&d("2.5"), u32::MAX).fractional_digit_count(), 64);
        assert_eq!(format_number(&d("1.5"), u8::MAX, ",").len(), 2 + 255);
    }

    #[test]
    fn numbers_format_like_php_number_format() {
        assert_eq!(format_number(&d("1234567.891"), 2, "."), "1.234.567,89");
        assert_eq!(format_number(&d("1234.5"), 2, ","), "1,234.50");
        assert_eq!(format_number(&d("999.5"), 0, ","), "1,000");
        assert_eq!(format_number(&d("-1234.5"), 0, " "), "-1 235");
        assert_eq!(format_number(&d("-0.001"), 2, ","), "0.00");
        assert_eq!(format_number(&d("12"), 0, ","), "12");
    }

    #[test]
    fn display_converts_from_base_and_places_the_symbol() {
        let mut vnd = currency("VND", "25000", 0, false);
        vnd.symbol = "₫".into();
        vnd.symbol_first = false;
        vnd.thousands = ".".into();
        assert_eq!(vnd.convert(&d("19.99")), d("499750.00"));
        assert_eq!(vnd.display(&d("-12.34"), false), "-308.500₫");
        let mut usd = currency("USD", "1", 2, true);
        usd.symbol = "$".into();
        assert_eq!(usd.display(&d("-1234.5"), true), "-$ 1,234.50");
        assert_eq!(usd.display(&d("0"), false), "$0.00");
    }
}
