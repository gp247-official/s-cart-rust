//! Numbers and dates of the product form: quantities follow `product_qty_decimal` (ADR PHP quantity-format-config),
//! money is never negative and fits `numeric(15,2)` (Q-C, as the PHP API rules), a promotion never ends before it
//! starts (Q-C), and dates are checked before they reach a `date` column.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-money-input-currency-hint
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

use gp247_core::kernel::round_half_away;
use laravel::numeric::Decimal;

use super::problems::CatalogRule;

/// Largest value of a `numeric(15,2)` column.
const NUMERIC_15_2_MAX: &str = "9999999999999.99";

/// Whether quantities are whole numbers or may hold two decimals.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantityMode {
    /// `product_qty_decimal` = 0: whole numbers.
    Whole,
    /// `product_qty_decimal` = 1: two decimals.
    Decimal,
}

impl QuantityMode {
    /// Mode of the switch.
    pub const fn of(decimal: bool) -> Self {
        if decimal { Self::Decimal } else { Self::Whole }
    }

    /// Smallest positive quantity: `1`, or `0.01` with decimals.
    fn step(self) -> &'static str {
        match self {
            Self::Whole => "1",
            Self::Decimal => "0.01",
        }
    }
}

/// A decimal typed in a form: `None` when nothing was typed.
///
/// # Errors
///
/// [`CatalogRule::NotNumber`] for text that is not a plain decimal.
fn number(raw: &str) -> Result<Option<Decimal>, CatalogRule> {
    let text = raw.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let plain = text
        .trim_start_matches(['-', '+'])
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.');
    if !plain || text.matches('.').count() > 1 || !text.chars().any(|c| c.is_ascii_digit()) {
        return Err(CatalogRule::NotNumber);
    }
    text.parse::<Decimal>().map(Some).map_err(|_| CatalogRule::NotNumber)
}

/// Upper bound of `numeric(15,2)`.
fn column_max() -> Decimal {
    NUMERIC_15_2_MAX.parse().unwrap_or_else(|_| Decimal::from(0))
}

/// Checks the bounds of `value` and rounds it to the two places the column keeps.
fn bounded(value: Decimal, min: Option<&str>) -> Result<Decimal, CatalogRule> {
    if let Some(min) = min
        && value < min.parse::<Decimal>().unwrap_or_else(|_| Decimal::from(0))
    {
        return Err(CatalogRule::BelowMinimum { min: min.to_string() });
    }
    if value.abs() > column_max() {
        return Err(CatalogRule::TooLarge);
    }
    Ok(round_half_away(&value, 2))
}

/// An amount of money in the base currency (`price`, `cost`, `price_promotion`, `add_price`): `0` when empty, never
/// negative (Q-C).
///
/// # Errors
///
/// [`CatalogRule::Required`] when `required` and empty; [`CatalogRule::NotNumber`], [`CatalogRule::BelowMinimum`]
/// or [`CatalogRule::TooLarge`].
///
/// AI-DLC: unit shop-admin · story US-SADM-money-input-currency-hint
pub fn money(raw: &str, required: bool) -> Result<Decimal, CatalogRule> {
    match number(raw)? {
        Some(value) => bounded(value, Some("0")),
        None if required => Err(CatalogRule::Required),
        None => Ok(Decimal::from(0)),
    }
}

/// A variant surcharge: may lower the price (as PHP stores it), bounded by the column.
///
/// # Errors
///
/// [`CatalogRule::NotNumber`] or [`CatalogRule::TooLarge`].
pub fn surcharge(raw: &str) -> Result<Decimal, CatalogRule> {
    match number(raw)? {
        Some(value) => bounded(value, None),
        None => Ok(Decimal::from(0)),
    }
}

/// A measure (`weight`, `length`, `width`, `height`): `0` when empty, never negative.
///
/// # Errors
///
/// [`CatalogRule::Required`] when `required` and empty; [`CatalogRule::NotNumber`], [`CatalogRule::BelowMinimum`]
/// or [`CatalogRule::TooLarge`].
pub fn measure(raw: &str, required: bool) -> Result<Decimal, CatalogRule> {
    money(raw, required)
}

/// A quantity in stock or the minimum order (`stock`, `minimum`): at least `0`, whole unless decimals are on.
///
/// # Errors
///
/// [`CatalogRule::Required`], [`CatalogRule::NotNumber`], [`CatalogRule::NotInteger`],
/// [`CatalogRule::BelowMinimum`] or [`CatalogRule::TooLarge`].
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub fn stock_quantity(raw: &str, mode: QuantityMode, required: bool) -> Result<Decimal, CatalogRule> {
    quantity(raw, mode, required, "0")
}

/// Quantity of a component in a combo: at least `1` (or `0.01` with decimals), `1` when empty.
///
/// # Errors
///
/// [`CatalogRule::NotNumber`], [`CatalogRule::NotInteger`], [`CatalogRule::BelowMinimum`] or
/// [`CatalogRule::TooLarge`].
pub fn component_quantity(raw: &str, mode: QuantityMode) -> Result<Decimal, CatalogRule> {
    if raw.trim().is_empty() {
        return Ok(Decimal::from(1));
    }
    quantity(raw, mode, true, mode.step())
}

/// A quantity at least `min`.
fn quantity(raw: &str, mode: QuantityMode, required: bool, min: &str) -> Result<Decimal, CatalogRule> {
    let Some(value) = number(raw)? else {
        return if required {
            Err(CatalogRule::Required)
        } else {
            Ok(Decimal::from(0))
        };
    };
    if mode == QuantityMode::Whole && !value.is_integer() {
        return Err(CatalogRule::NotInteger);
    }
    bounded(value, Some(min))
}

/// A sort position: a whole number from `0`, `0` when empty.
///
/// # Errors
///
/// [`CatalogRule::NotNumber`], [`CatalogRule::NotInteger`], [`CatalogRule::BelowMinimum`] or
/// [`CatalogRule::TooLarge`].
pub fn sort_order(raw: &str) -> Result<i32, CatalogRule> {
    let Some(value) = number(raw)? else {
        return Ok(0);
    };
    if !value.is_integer() {
        return Err(CatalogRule::NotInteger);
    }
    if value < Decimal::from(0) {
        return Err(CatalogRule::BelowMinimum { min: "0".into() });
    }
    value
        .to_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or(CatalogRule::TooLarge)
}

/// Days in `month` of `year`.
const fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `YYYY-MM-DD` checked as a real calendar day.
fn calendar_day(text: &str) -> Option<String> {
    let parts: Vec<&str> = text.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return None;
    };
    let digits = |part: &str, len: usize| part.len() == len && part.chars().all(|c| c.is_ascii_digit());
    if !(digits(year, 4) && digits(month, 2) && digits(day, 2)) {
        return None;
    }
    let (y, m, d) = (
        year.parse::<u32>().ok()?,
        month.parse::<u32>().ok()?,
        day.parse::<u32>().ok()?,
    );
    ((1..=12).contains(&m) && (1..=days_in_month(y, m)).contains(&d) && y >= 1).then(|| text.to_string())
}

/// An optional day (`date_available`): `None` when empty.
///
/// # Errors
///
/// [`CatalogRule::Required`] when `required` and empty; [`CatalogRule::NotDate`].
pub fn optional_day(raw: &str, required: bool) -> Result<Option<String>, CatalogRule> {
    let text = raw.trim();
    if text.is_empty() {
        return if required { Err(CatalogRule::Required) } else { Ok(None) };
    }
    calendar_day(text).map(Some).ok_or(CatalogRule::NotDate)
}

/// An optional moment `YYYY-MM-DD`, `YYYY-MM-DD HH:MM` or `YYYY-MM-DDTHH:MM[:SS]`, normalised to
/// `YYYY-MM-DD HH:MM:SS` (`None` when empty).
///
/// # Errors
///
/// [`CatalogRule::NotDate`].
pub fn optional_moment(raw: &str) -> Result<Option<String>, CatalogRule> {
    let text = raw.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let (day, time) = text.split_once(['T', ' ']).unwrap_or((text, "00:00:00"));
    let day = calendar_day(day).ok_or(CatalogRule::NotDate)?;
    let fields: Vec<&str> = time.split(':').collect();
    let valid = (2..=3).contains(&fields.len())
        && fields
            .iter()
            .all(|f| f.len() == 2 && f.chars().all(|c| c.is_ascii_digit()))
        && fields
            .first()
            .and_then(|h| h.parse::<u32>().ok())
            .is_some_and(|h| h < 24)
        && fields.iter().skip(1).all(|f| f.parse::<u32>().is_ok_and(|v| v < 60));
    if !valid {
        return Err(CatalogRule::NotDate);
    }
    let seconds = fields.get(2).copied().unwrap_or("00");
    Ok(Some(format!("{day} {}:{}:{seconds}", fields[0], fields[1])))
}

/// Checks that a promotion does not end before it starts (moments as [`optional_moment`] returns them).
///
/// # Errors
///
/// [`CatalogRule::EndsBeforeStart`].
pub fn promotion_period(start: Option<&str>, end: Option<&str>) -> Result<(), CatalogRule> {
    match (start, end) {
        (Some(start), Some(end)) if end < start => Err(CatalogRule::EndsBeforeStart),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    #[test]
    fn money_is_never_negative_and_fits_the_column() {
        assert_eq!(money("12.345", false).unwrap(), d("12.35"));
        assert_eq!(money("", false).unwrap(), d("0"));
        assert_eq!(money("", true), Err(CatalogRule::Required));
        assert_eq!(money("-1", false), Err(CatalogRule::BelowMinimum { min: "0".into() }));
        assert_eq!(money("99999999999999", false), Err(CatalogRule::TooLarge));
        for bad in ["abc", "1,5", "1.2.3", "1e5", "."] {
            assert_eq!(money(bad, false), Err(CatalogRule::NotNumber), "{bad}");
        }
    }

    #[test]
    fn a_surcharge_may_be_negative() {
        assert_eq!(surcharge("-5").unwrap(), d("-5.00"));
        assert_eq!(surcharge("").unwrap(), d("0"));
    }

    #[test]
    fn quantities_are_whole_unless_decimals_are_switched_on() {
        assert_eq!(stock_quantity("3", QuantityMode::Whole, false).unwrap(), d("3"));
        assert_eq!(
            stock_quantity("1.5", QuantityMode::Whole, false),
            Err(CatalogRule::NotInteger)
        );
        assert_eq!(stock_quantity("1.5", QuantityMode::Decimal, false).unwrap(), d("1.50"));
        assert_eq!(
            stock_quantity("-1", QuantityMode::Decimal, false),
            Err(CatalogRule::BelowMinimum { min: "0".into() })
        );
        assert_eq!(
            stock_quantity("", QuantityMode::Whole, true),
            Err(CatalogRule::Required)
        );
        assert_eq!(stock_quantity("", QuantityMode::Whole, false).unwrap(), d("0"));
    }

    #[test]
    fn a_component_counts_at_least_one_step() {
        assert_eq!(component_quantity("", QuantityMode::Whole).unwrap(), d("1"));
        assert_eq!(
            component_quantity("0", QuantityMode::Whole),
            Err(CatalogRule::BelowMinimum { min: "1".into() })
        );
        assert_eq!(component_quantity("0.5", QuantityMode::Decimal).unwrap(), d("0.50"));
        assert_eq!(
            component_quantity("0", QuantityMode::Decimal),
            Err(CatalogRule::BelowMinimum { min: "0.01".into() })
        );
    }

    #[test]
    fn sort_positions_are_whole_and_not_negative() {
        assert_eq!(sort_order("").unwrap(), 0);
        assert_eq!(sort_order("7").unwrap(), 7);
        assert_eq!(sort_order("-1"), Err(CatalogRule::BelowMinimum { min: "0".into() }));
        assert_eq!(sort_order("1.5"), Err(CatalogRule::NotInteger));
        assert_eq!(sort_order("99999999999"), Err(CatalogRule::TooLarge));
    }

    #[test]
    fn days_are_real_calendar_days() {
        assert_eq!(
            optional_day("2024-02-29", false).unwrap().as_deref(),
            Some("2024-02-29")
        );
        assert_eq!(optional_day("", false).unwrap(), None);
        assert_eq!(optional_day("", true), Err(CatalogRule::Required));
        for bad in ["2023-02-29", "2024-13-01", "24-01-01", "2024/01/01", "x"] {
            assert_eq!(optional_day(bad, false), Err(CatalogRule::NotDate), "{bad}");
        }
    }

    #[test]
    fn moments_are_normalised_and_checked() {
        assert_eq!(
            optional_moment("2026-12-08").unwrap().as_deref(),
            Some("2026-12-08 00:00:00")
        );
        assert_eq!(
            optional_moment("2026-12-08T09:30").unwrap().as_deref(),
            Some("2026-12-08 09:30:00")
        );
        assert_eq!(
            optional_moment("2026-12-08 09:30:15").unwrap().as_deref(),
            Some("2026-12-08 09:30:15")
        );
        assert_eq!(optional_moment(" ").unwrap(), None);
        for bad in ["2026-12-08 25:00", "2026-12-08T09", "2026-12-08 09:61", "2026-12-32"] {
            assert_eq!(optional_moment(bad), Err(CatalogRule::NotDate), "{bad}");
        }
    }

    #[test]
    fn a_promotion_cannot_end_before_it_starts() {
        assert!(promotion_period(Some("2026-01-01 00:00:00"), Some("2026-01-02 00:00:00")).is_ok());
        assert!(promotion_period(None, Some("2026-01-02 00:00:00")).is_ok());
        assert_eq!(
            promotion_period(Some("2026-01-02 00:00:00"), Some("2026-01-01 00:00:00")),
            Err(CatalogRule::EndsBeforeStart)
        );
    }

    #[test]
    fn the_mode_follows_the_switch() {
        assert_eq!(QuantityMode::of(true), QuantityMode::Decimal);
        assert_eq!(QuantityMode::of(false), QuantityMode::Whole);
    }
}
