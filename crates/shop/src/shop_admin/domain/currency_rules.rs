//! Rules of the currency screen (ADR-shop-admin-currency-base-invariant): the fields of a currency, the base
//! currency that no screen may edit or delete, the four reasons a currency cannot be deleted, the switch-off of a
//! store's default currency, and the rate suggested for the outgoing base when the base changes.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-CMP-base-currency-explicit
// @aidlc-story US-SADM-currency-delete-guard
// @aidlc-story US-SADM-currency-rebase-ui
// @aidlc-adr ADR-shop-admin-currency-base-invariant

use gp247_core::kernel::{ExchangeRate, round_half_away};
use laravel::numeric::Decimal;

use super::problems::{CatalogProblem, CatalogRule, Problems, flag, required_text};
use super::product_numbers::sort_order;

/// Longest name.
pub const NAME_MAX: usize = 100;
/// Longest code (`varchar(10)`).
pub const CODE_MAX: usize = 10;
/// Longest symbol (`varchar(10)`; S-Cart PHP checked 20).
pub const SYMBOL_MAX: usize = 10;
/// Longest thousands separator.
pub const THOUSANDS_MAX: usize = 2;
/// Most decimal places shown.
pub const PRECISION_MAX: i16 = 8;
/// Decimal places of a suggested exchange rate (`numeric(16,6)`).
const RATE_PLACES: u32 = 6;

/// A currency as the form submits it.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurrencyInput {
    /// Name.
    pub name: String,
    /// Code (`USD`).
    pub code: String,
    /// Symbol.
    pub symbol: String,
    /// Units of this currency per base unit.
    pub exchange_rate: String,
    /// Decimal places shown.
    pub precision: String,
    /// Whether the symbol comes first.
    pub symbol_first: String,
    /// Thousands separator.
    pub thousands: String,
    /// Sort position.
    pub sort: String,
    /// Switch.
    pub status: String,
}

/// A currency checked against the field rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrencyFields {
    /// Name.
    pub name: String,
    /// Code.
    pub code: String,
    /// Symbol.
    pub symbol: String,
    /// Exchange rate.
    pub exchange_rate: Decimal,
    /// Decimal places shown.
    pub precision: i16,
    /// `1` symbol first.
    pub symbol_first: i16,
    /// Thousands separator.
    pub thousands: String,
    /// Sort position.
    pub sort: i32,
    /// `1` offered on the storefront.
    pub status: i16,
}

/// Checks the fields of a currency (uniqueness of the code is checked against stored rows by the caller).
///
/// # Errors
///
/// Every refused field.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub fn review(input: &CurrencyInput) -> Result<CurrencyFields, Vec<CatalogProblem>> {
    let mut problems = Problems::new();
    let name = problems.take("name", required_text(&input.name, NAME_MAX));
    let code = problems.take(
        "code",
        required_text(&input.code, CODE_MAX).and_then(|code| {
            if code.chars().any(char::is_whitespace) {
                Err(CatalogRule::NotAllowed)
            } else {
                Ok(code)
            }
        }),
    );
    let symbol = problems.take("symbol", required_text(&input.symbol, SYMBOL_MAX));
    let exchange_rate = problems.take(
        "exchange_rate",
        ExchangeRate::parse(&input.exchange_rate)
            .map(|rate| rate.value().clone())
            .map_err(|_| CatalogRule::NotNumber),
    );
    let precision = problems.take("precision", precision(&input.precision));
    let thousands = problems.take("thousands", required_text(&input.thousands, THOUSANDS_MAX));
    let sort = problems.take("sort", sort_order(&input.sort));
    match (name, code, symbol, exchange_rate, precision, thousands, sort) {
        (Some(name), Some(code), Some(symbol), Some(exchange_rate), Some(precision), Some(thousands), Some(sort))
            if problems.is_empty() =>
        {
            Ok(CurrencyFields {
                name,
                code,
                symbol,
                exchange_rate,
                precision,
                symbol_first: flag(&input.symbol_first),
                thousands,
                sort,
                status: flag(&input.status),
            })
        }
        _ => Err(problems.into_vec()),
    }
}

/// Decimal places shown, `0..=8`.
fn precision(raw: &str) -> Result<i16, CatalogRule> {
    let value = raw.trim().parse::<i16>().map_err(|_| CatalogRule::NotInteger)?;
    if (0..=PRECISION_MAX).contains(&value) {
        Ok(value)
    } else {
        Err(CatalogRule::TooLarge)
    }
}

/// What the stored data says about a currency, read in the same transaction as the write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CurrencyFacts {
    /// Whether it is the base currency.
    pub is_base: bool,
    /// Whether it is offered on the storefront.
    pub active: bool,
    /// Stores showing prices in it by default.
    pub store_defaults: u64,
    /// Whether some order was placed in it.
    pub has_orders: bool,
    /// Active currencies in all.
    pub active_count: u64,
}

/// Why a currency cannot be deleted, in the order S-Cart PHP checks.
///
/// AI-DLC: unit shop-admin · story US-SADM-currency-delete-guard
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteBlock {
    /// It is the base currency.
    Base,
    /// A store shows prices in it by default.
    StoreDefault,
    /// Orders were placed in it.
    InUse,
    /// It is the last active currency.
    LastActive,
}

impl DeleteBlock {
    /// Translation key of the reason.
    pub fn message_key(self) -> &'static str {
        match self {
            Self::Base => "admin.currency.delete_blocked_base",
            Self::StoreDefault => "admin.currency.delete_blocked_default",
            Self::InUse => "admin.currency.delete_blocked_in_use",
            Self::LastActive => "admin.currency.delete_blocked_last_active",
        }
    }
}

/// The first reason the currency described by `facts` cannot be deleted, if any.
///
/// AI-DLC: unit shop-admin · story US-SADM-currency-delete-guard
pub fn delete_block(facts: &CurrencyFacts) -> Option<DeleteBlock> {
    if facts.is_base {
        Some(DeleteBlock::Base)
    } else if facts.store_defaults > 0 {
        Some(DeleteBlock::StoreDefault)
    } else if facts.has_orders {
        Some(DeleteBlock::InUse)
    } else if facts.active && facts.active_count <= 1 {
        Some(DeleteBlock::LastActive)
    } else {
        None
    }
}

/// Why changing a stored currency other than the base to `fields` is refused: a store's default currency stays active
/// and keeps its code; a currency with orders keeps its code, so stored orders still name it. (Of the base, only what
/// says how amounts look is written at all.)
///
/// AI-DLC: unit shop-admin · story US-CMP-base-currency-explicit
pub fn edit_problems(facts: &CurrencyFacts, stored_code: &str, fields: &CurrencyFields) -> Vec<CatalogProblem> {
    let locked =
        |field: &str, key: &'static str| CatalogProblem::new(field, CatalogRule::Explained { key, count: None });
    let mut problems = Vec::new();
    if fields.status != 1 && facts.store_defaults > 0 {
        problems.push(locked("status", "admin.currency.status_blocked_default"));
    }
    if fields.code != stored_code && (facts.store_defaults > 0 || facts.has_orders) {
        problems.push(locked("code", "admin.currency.code_locked"));
    }
    problems
}

/// Whether a form was opened while another currency than `current` was the base, so the rates in it are measured against
/// the wrong one. `opened` is the base code the form carries: `None` for a caller without a form, blank when the shop
/// had no base.
///
/// AI-DLC: unit shop-admin · story US-SADM-currency-rebase-ui
pub fn opened_on_another_base(opened: Option<&str>, current: Option<&str>) -> bool {
    opened.is_some_and(|opened| opened != current.unwrap_or_default())
}

/// Rate suggested for the outgoing base when `target_rate` (the target's rate in base units) becomes the base:
/// `1 / target_rate` to six places, or `None` when that rounds to nothing.
///
/// AI-DLC: unit shop-admin · story US-SADM-currency-rebase-ui
pub fn suggested_old_base_rate(target_rate: &Decimal) -> Option<Decimal> {
    if *target_rate <= Decimal::from(0) {
        return None;
    }
    let suggestion = round_half_away(&(Decimal::from(1) / target_rate.clone()), RATE_PLACES).normalized();
    (suggestion > Decimal::from(0)).then_some(suggestion)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A complete form for `code`.
    fn input(code: &str) -> CurrencyInput {
        CurrencyInput {
            name: "Dong".into(),
            code: code.into(),
            symbol: "₫".into(),
            exchange_rate: "25000".into(),
            precision: "0".into(),
            symbol_first: "0".into(),
            thousands: ".".into(),
            sort: "2".into(),
            status: "1".into(),
        }
    }

    #[test]
    fn a_complete_currency_is_accepted() {
        let fields = review(&input("VND")).expect("accepted");
        assert_eq!(fields.exchange_rate, Decimal::from(25000));
        assert_eq!((fields.precision, fields.status, fields.sort), (0, 1, 2));
    }

    #[test]
    fn rates_codes_symbols_and_precision_are_bounded() {
        let mut bad = input("VN D");
        bad.exchange_rate = "0".into();
        bad.symbol = "x".repeat(11);
        bad.precision = "9".into();
        bad.thousands = String::new();
        let problems = review(&bad).expect_err("refused");
        let fields: Vec<&str> = problems.iter().map(|p| p.field.as_str()).collect();
        assert_eq!(fields, ["code", "symbol", "exchange_rate", "precision", "thousands"]);
        let mut fine = input("JPY");
        fine.exchange_rate = "0.0000001".into();
        assert!(review(&fine).is_err(), "a rate that would round to zero");
    }

    #[test]
    fn deletion_is_refused_for_the_four_reasons_in_order() {
        let base = CurrencyFacts {
            is_base: true,
            store_defaults: 1,
            ..CurrencyFacts::default()
        };
        assert_eq!(delete_block(&base), Some(DeleteBlock::Base));
        let default = CurrencyFacts {
            store_defaults: 2,
            has_orders: true,
            ..CurrencyFacts::default()
        };
        assert_eq!(delete_block(&default), Some(DeleteBlock::StoreDefault));
        let used = CurrencyFacts {
            has_orders: true,
            ..CurrencyFacts::default()
        };
        assert_eq!(delete_block(&used), Some(DeleteBlock::InUse));
        let last = CurrencyFacts {
            active: true,
            active_count: 1,
            ..CurrencyFacts::default()
        };
        assert_eq!(delete_block(&last), Some(DeleteBlock::LastActive));
        let free = CurrencyFacts {
            active: true,
            active_count: 3,
            ..CurrencyFacts::default()
        };
        assert_eq!(delete_block(&free), None);
        assert_eq!(DeleteBlock::InUse.message_key(), "admin.currency.delete_blocked_in_use");
    }

    #[test]
    fn store_defaults_are_protected_from_edits() {
        let fields = review(&input("VND")).expect("accepted");
        let default = CurrencyFacts {
            store_defaults: 1,
            ..CurrencyFacts::default()
        };
        let mut off = fields.clone();
        off.status = 0;
        off.code = "VNX".into();
        let problems = edit_problems(&default, "VND", &off);
        let fields_hit: Vec<&str> = problems.iter().map(|p| p.field.as_str()).collect();
        assert_eq!(fields_hit, ["status", "code"]);
        assert!(edit_problems(&CurrencyFacts::default(), "VND", &off).is_empty());
    }

    #[test]
    fn a_form_belongs_to_the_base_it_was_opened_with() {
        assert!(opened_on_another_base(Some("USD"), Some("VND")));
        assert!(!opened_on_another_base(Some("VND"), Some("VND")));
        assert!(
            !opened_on_another_base(None, Some("VND")),
            "no form, nothing to compare"
        );
        assert!(!opened_on_another_base(Some(""), None), "no base then, no base now");
        assert!(opened_on_another_base(Some(""), Some("VND")));
    }

    #[test]
    fn the_suggested_rate_is_the_inverse_to_six_places() {
        assert_eq!(
            suggested_old_base_rate(&Decimal::from(25000)),
            Some("0.00004".parse().expect("decimal"))
        );
        assert_eq!(
            suggested_old_base_rate(&"0.8".parse().expect("decimal")),
            Some("1.25".parse().expect("decimal"))
        );
        assert_eq!(suggested_old_base_rate(&Decimal::from(10_000_000)), None);
        assert_eq!(suggested_old_base_rate(&Decimal::from(0)), None);
    }
}
