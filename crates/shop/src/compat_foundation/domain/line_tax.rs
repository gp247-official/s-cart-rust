//! Line tax: exclusive, rounded once per line (PHP `gp247_line_tax`).
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-tax-rate-precision
// @aidlc-story US-LW-order-money-currency-precision
// @aidlc-story US-compat-foundation-domain-port-verified

use gp247_core::kernel::round_half_away;
use laravel::numeric::Decimal;

/// Decimal places of every money figure the shop stores.
pub const MONEY_PLACES: u32 = 2;

/// Tax of a taxable amount at `rate` percent, rounded half away from zero to 2 places.
///
/// Rounding the whole line once (not each unit) avoids the per-unit cent drift; the order tax is the sum of
/// these line taxes.
///
/// AI-DLC: unit compat-foundation · story US-CMP-tax-rate-precision
pub fn tax_on(taxable: &Decimal, rate_percent: &Decimal) -> Decimal {
    tax_on_at(taxable, rate_percent, MONEY_PLACES)
}

/// [`tax_on`] rounded to `places`: a document in a currency without decimals is taxed in whole units.
///
/// AI-DLC: unit compat-foundation · story US-LW-order-money-currency-precision
pub fn tax_on_at(taxable: &Decimal, rate_percent: &Decimal, places: u32) -> Decimal {
    round_half_away(&(taxable * rate_percent / Decimal::from(100)), places)
}

/// Tax of a line of `qty` units at `unit_price` (option surcharges included, already in the order currency).
///
/// AI-DLC: unit compat-foundation · story US-CMP-tax-rate-precision
pub fn line_tax(unit_price: &Decimal, qty: &Decimal, rate_percent: &Decimal) -> Decimal {
    tax_on(&(unit_price * qty), rate_percent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    #[test]
    fn the_line_is_rounded_once_not_each_unit() {
        // 3 × round(33.33 × 8.375%) would be 8.37 too here, so check a case where per-unit rounding differs.
        assert_eq!(line_tax(&d("0.10"), &d("3"), &d("5")), d("0.02"));
        assert_eq!(line_tax(&d("33.33"), &d("3"), &d("8.375")), d("8.37"));
        assert_eq!(tax_on(&d("0"), &d("10")), d("0.00"));
        assert_eq!(tax_on_at(&d("2999"), &d("10"), 0), d("300"));
    }
}
