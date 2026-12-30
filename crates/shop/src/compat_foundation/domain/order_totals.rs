//! Order money: sign map and document total (PHP `ShopOrderTotal::SIGN_MAP`, `signOf`, `computeTotals`).
//!
//! Every stored figure is a non-negative magnitude; the sign lives in the formula
//! `total = subtotal + tax + shipping + other_fee − discount`. A payment (`received`) is not part of the
//! document total (canonical domain model `shop_order-money-totals`, D1–D5).
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-public-release-migration-contract
// @aidlc-story US-compat-foundation-domain-port-verified
// @aidlc-story US-LW-order-money-currency-precision

use laravel::numeric::Decimal;

use super::discount_allocation::allocate_discount_at;
use super::line_tax::{MONEY_PLACES, tax_on_at};

/// Total-row code of the order discount.
pub const DISCOUNT: &str = "discount";
/// Legacy total-row code of a payment; never counted in the total.
pub const RECEIVED: &str = "received";

/// Codes that do not add +1 to the total. Unknown codes (a plugin's own line) add to the order, the safe
/// reading: a plugin that means "deduct" must be listed here.
const SIGN_MAP: [(&str, i8); 3] = [("shipping", 1), ("other_fee", 1), (DISCOUNT, -1)];

/// Sign of a total row by its code: `-1` for a deduction, `+1` otherwise.
///
/// AI-DLC: unit compat-foundation · story US-CMP-public-release-migration-contract
pub fn sign_of(code: &str) -> i8 {
    SIGN_MAP
        .iter()
        .find(|(known, _)| *known == code)
        .map_or(1, |(_, sign)| *sign)
}

/// A goods line of the order: its subtotal (no tax) and its tax rate in percent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLine {
    /// Line amount without tax, in the order currency.
    pub subtotal: Decimal,
    /// Tax rate in percent (up to 4 decimals).
    pub tax_rate: Decimal,
}

/// A total row added by shipping, discount, fee or plugin methods; `value` is a non-negative magnitude.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotalRow {
    /// Row code (`shipping`, `discount`, `other_fee`, a plugin code…).
    pub code: String,
    /// Magnitude of the row.
    pub value: Decimal,
}

/// Money figures of an order document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderTotals {
    /// Sum of line subtotals.
    pub subtotal: Decimal,
    /// Discount actually applied: the discount rows capped at the goods, the figure to store in the `discount`
    /// row.
    pub discount: Decimal,
    /// Discount share of each line, same order as the lines.
    pub discount_shares: Vec<Decimal>,
    /// Tax of each line, charged on what is left after its discount share.
    pub line_taxes: Vec<Decimal>,
    /// Sum of line taxes.
    pub tax: Decimal,
    /// Document total, unrounded like PHP (rounded to 2 places when stored).
    pub total: Decimal,
}

/// Computes the order document figures: discount allocated to lines before tax, line taxes, signed total.
///
/// `rows` are the method rows of the order only (shipping, discount, other fees, plugin codes), as PHP
/// passes them: every code except `discount` and `received` is added with a `+` sign, so passing the stored
/// `subtotal`, `tax` or `total` rows back in would count them twice.
///
/// Each `discount` row is capped at what is left of the goods (rows taken in order, a negative value counts as
/// zero), so the discounts never exceed the subtotal and the total never goes below zero; shipping and fees are
/// still charged in full.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
pub fn compute_totals(lines: &[OrderLine], rows: &[TotalRow]) -> OrderTotals {
    compute_totals_at(lines, rows, MONEY_PLACES)
}

/// [`compute_totals`] with discount shares and line taxes rounded to `places`, the decimals of the document's currency.
///
/// AI-DLC: unit compat-foundation · story US-LW-order-money-currency-precision
pub fn compute_totals_at(lines: &[OrderLine], rows: &[TotalRow], places: u32) -> OrderTotals {
    let zero = Decimal::from(0);
    let subtotals: Vec<Decimal> = lines.iter().map(|line| line.subtotal.clone()).collect();
    let subtotal: Decimal = subtotals.iter().sum();
    let mut room = if subtotal > zero {
        subtotal.clone()
    } else {
        zero.clone()
    };
    let mut discount = zero.clone();
    let applied: Vec<Decimal> = rows
        .iter()
        .map(|row| {
            if row.code != DISCOUNT {
                return row.value.clone();
            }
            let wanted = if row.value > zero {
                row.value.clone()
            } else {
                zero.clone()
            };
            let taken = if wanted < room { wanted } else { room.clone() };
            room -= &taken;
            discount += &taken;
            taken
        })
        .collect();
    let discount_shares = allocate_discount_at(&subtotals, &discount, places);
    let line_taxes: Vec<Decimal> = lines
        .iter()
        .zip(&discount_shares)
        .map(|(line, share)| tax_on_at(&(&line.subtotal - share), &line.tax_rate, places))
        .collect();
    let tax: Decimal = line_taxes.iter().sum();
    let mut total = &subtotal + &tax;
    for (row, value) in rows.iter().zip(&applied).filter(|(row, _)| row.code != RECEIVED) {
        total += Decimal::from(sign_of(&row.code)) * value;
    }
    OrderTotals {
        subtotal,
        discount,
        discount_shares,
        line_taxes,
        tax,
        total,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    #[test]
    fn deductions_are_signed_by_code_and_payments_never_count() {
        assert_eq!(sign_of("discount"), -1);
        assert_eq!(sign_of("shipping"), 1);
        assert_eq!(sign_of("gift_wrap"), 1);
        let lines = [OrderLine {
            subtotal: d("100"),
            tax_rate: d("10"),
        }];
        let rows = [
            TotalRow {
                code: "discount".into(),
                value: d("10"),
            },
            TotalRow {
                code: "received".into(),
                value: d("50"),
            },
        ];
        let totals = compute_totals(&lines, &rows);
        assert_eq!(totals.tax, d("9.00"));
        assert_eq!(totals.total, d("99.00"));
        assert_eq!(totals.discount_shares, [d("10.00")]);
        assert_eq!(totals.discount, d("10"));
    }

    #[test]
    fn a_discount_above_the_goods_is_capped_so_the_total_never_goes_negative() {
        let lines = [OrderLine {
            subtotal: d("20"),
            tax_rate: d("10"),
        }];
        let row = |code: &str, value: &str| TotalRow {
            code: code.into(),
            value: d(value),
        };
        let totals = compute_totals(
            &lines,
            &[row("discount", "15"), row("discount", "10"), row("shipping", "5")],
        );
        assert_eq!(
            totals.discount,
            d("20"),
            "the second discount only takes what is left of the goods"
        );
        assert_eq!(totals.tax, d("0.00"));
        assert_eq!(totals.total, d("5.00"), "shipping is still charged");
        let negative = compute_totals(&lines, &[row("discount", "-3")]);
        assert_eq!(negative.discount, d("0"));
        assert_eq!(negative.total, d("22.00"));
    }
}
