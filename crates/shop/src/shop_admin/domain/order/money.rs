//! Money of an order document (ADR-shop-admin-order-service-layer decision 1, domain model `shop_order-money-totals`):
//! the fee rows an administrator may type, and the one computation every write path uses — the discount capped at
//! the goods and shared over the lines before tax, line taxes, the total (never negative). It calls the rules ported
//! with shared test vectors (`compute_totals_at`).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-discount-pre-tax
// @aidlc-story US-SADM-money-sign-convention
// @aidlc-adr ADR-shop-admin-order-service-layer

use gp247_core::kernel::money::round_half_away;
use laravel::numeric::Decimal;

use crate::compat_foundation::domain::order_totals::{
    OrderLine as TotalsLine, OrderTotals, TotalRow, compute_totals_at,
};

/// Fee rows of an order an administrator edits (S-Cart PHP `updateTotalRow` whitelist).
pub const FEE_CODES: [&str; 3] = ["shipping", "discount", "other_fee"];
/// Largest fee.
const MAX_FEE: i64 = 500_000_000_000;

/// The total rows of a new order: code and sort (S-Cart PHP `postCreate`).
pub const TOTAL_ROWS: [(&str, i32); 6] = [
    ("subtotal", 1),
    ("tax", 2),
    ("shipping", 10),
    ("discount", 20),
    ("other_fee", 80),
    ("total", 100),
];

/// Why a fee was refused.
///
/// AI-DLC: unit shop-admin · story US-SADM-money-sign-convention
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeeProblem {
    /// Not a fee row an administrator edits.
    UnknownRow,
    /// Negative, too large or with more decimals than the currency has.
    Invalid,
    /// A discount above the goods (DO9 — refused rather than capped silently).
    DiscountOverSubtotal,
}

/// Checks a fee row typed on the order screen.
///
/// # Errors
///
/// The [`FeeProblem`].
///
/// AI-DLC: unit shop-admin · story US-SADM-order-discount-pre-tax
pub fn check_fee(code: &str, value: &Decimal, subtotal: &Decimal, precision: u8) -> Result<(), FeeProblem> {
    if !FEE_CODES.contains(&code) {
        return Err(FeeProblem::UnknownRow);
    }
    if *value < Decimal::from(0)
        || *value > Decimal::from(MAX_FEE)
        || value.normalized().fractional_digit_count() > i64::from(precision.min(2))
    {
        return Err(FeeProblem::Invalid);
    }
    if code == "discount" && value > subtotal {
        return Err(FeeProblem::DiscountOverSubtotal);
    }
    Ok(())
}

/// Figures of an order after a change, rounded as stored (`numeric(15,2)`).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-discount-pre-tax
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recomputed {
    /// Sum of line amounts.
    pub subtotal: Decimal,
    /// Discount applied.
    pub discount: Decimal,
    /// Discount share of each line.
    pub shares: Vec<Decimal>,
    /// Tax of each line.
    pub line_taxes: Vec<Decimal>,
    /// Sum of line taxes.
    pub tax: Decimal,
    /// Document total.
    pub total: Decimal,
}

/// Decimals the amounts of an order in a currency of `precision` decimals have: at most the two its columns hold.
///
/// AI-DLC: unit shop-admin · story US-LW-order-money-currency-precision
pub fn places_of(precision: u8) -> u32 {
    u32::from(precision.min(2))
}

/// Recomputes an order from its lines `(amount without tax, tax rate %)` and fee rows, from scratch every time; discount
/// shares and taxes have `places` decimals.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-discount-pre-tax
pub fn recompute(
    lines: &[(Decimal, Decimal)],
    shipping: &Decimal,
    discount: &Decimal,
    other_fee: &Decimal,
    places: u32,
) -> Recomputed {
    let lines: Vec<TotalsLine> = lines
        .iter()
        .map(|(subtotal, tax_rate)| TotalsLine {
            subtotal: subtotal.clone(),
            tax_rate: tax_rate.clone(),
        })
        .collect();
    let rows =
        [("shipping", shipping), ("discount", discount), ("other_fee", other_fee)].map(|(code, value)| TotalRow {
            code: code.to_string(),
            value: value.clone(),
        });
    let OrderTotals {
        subtotal,
        discount,
        discount_shares,
        line_taxes,
        tax,
        total,
    } = compute_totals_at(&lines, &rows, places);
    let two = |v: &Decimal| round_half_away(v, 2);
    Recomputed {
        subtotal: two(&subtotal),
        discount: two(&discount),
        shares: discount_shares.iter().map(two).collect(),
        line_taxes: line_taxes.iter().map(two).collect(),
        tax: two(&tax),
        total: two(&total),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    #[test]
    fn only_shipping_discount_and_other_fee_are_typed_and_never_negative() {
        assert_eq!(check_fee("total", &d("1"), &d("10"), 2), Err(FeeProblem::UnknownRow));
        assert_eq!(check_fee("shipping", &d("-1"), &d("10"), 2), Err(FeeProblem::Invalid));
        assert_eq!(
            check_fee("shipping", &d("1.5"), &d("10"), 0),
            Err(FeeProblem::Invalid),
            "VND has no decimals"
        );
        assert_eq!(
            check_fee("discount", &d("10.01"), &d("10"), 2),
            Err(FeeProblem::DiscountOverSubtotal)
        );
        assert_eq!(check_fee("discount", &d("10"), &d("10"), 2), Ok(()));
        assert_eq!(check_fee("other_fee", &d("3"), &d("0"), 2), Ok(()));
    }

    #[test]
    fn the_discount_is_shared_before_tax_and_the_total_is_signed() {
        let money = recompute(&[(d("60"), d("10")), (d("40"), d("0"))], &d("5"), &d("10"), &d("1"), 2);
        assert_eq!(money.subtotal, d("100"));
        assert_eq!(money.shares, vec![d("6"), d("4")]);
        assert_eq!(money.line_taxes, vec![d("5.4"), d("0")]);
        assert_eq!(money.tax, d("5.4"));
        assert_eq!(money.total, d("101.4"));
    }

    #[test]
    fn an_order_in_a_currency_without_decimals_has_none() {
        let money = recompute(
            &[(d("2999"), d("10")), (d("1499"), d("10"))],
            &d("0"),
            &d("100"),
            &d("0"),
            0,
        );
        assert_eq!(money.shares, vec![d("67"), d("33")]);
        assert_eq!(money.line_taxes, vec![d("293"), d("147")]);
        assert_eq!(money.total, d("4838"));
        assert_eq!((places_of(0), places_of(2), places_of(3)), (0, 2, 2));
    }

    #[test]
    fn a_discount_above_the_goods_never_makes_the_total_negative() {
        let money = recompute(&[(d("20"), d("0"))], &d("5"), &d("25"), &d("0"), 2);
        assert_eq!((money.discount, money.total), (d("20"), d("5")));
    }
}
