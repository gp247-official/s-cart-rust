//! The one computation of what a shopper pays: the cart, every checkout step, the confirmation, the order and the
//! tracking events all show the figures of this function, so none of them can disagree with the order
//! (ADR-storefront-checkout-quote-money). Amounts have the decimals of the currency (at most the two an order stores),
//! rounded half away from zero at three places — the unit price after conversion, the line, the line tax — and every
//! total is a plain sum of those.
// @aidlc-unit storefront
// @aidlc-story US-LW-order-money-currency-precision
// @aidlc-story US-LW-checkout-total-freshness
// @aidlc-story US-LW-checkout-total-sign-alignment
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-adr ADR-storefront-checkout-quote-money

use gp247_core::kernel::{Currency, round_half_away};
use laravel::numeric::Decimal;

use crate::compat_foundation::domain::order_totals::{OrderLine, TotalRow, compute_totals_at};
use crate::shop_admin::domain::order::lines::line_amount;
use crate::shop_admin::domain::order::money::places_of;

/// A line to quote, its price in the base currency.
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteLine {
    /// Price of one unit with the add-ons of its options, base currency.
    pub base_price: Decimal,
    /// Quantity.
    pub qty: Decimal,
    /// Tax rate in percent.
    pub tax_rate: Decimal,
}

/// A quoted line, in the currency of the quote.
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotedLine {
    /// Price of one unit.
    pub price: Decimal,
    /// Price of the line without tax: always `price × quantity`.
    pub amount: Decimal,
    /// Tax of the line.
    pub tax: Decimal,
}

/// What a shopper pays, in the currency of the quote.
///
/// AI-DLC: unit storefront · story US-LW-checkout-total-freshness
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    /// Lines, in the order given.
    pub lines: Vec<QuotedLine>,
    /// Sum of the lines.
    pub subtotal: Decimal,
    /// Sum of the line taxes.
    pub tax: Decimal,
    /// Shipping fee.
    pub shipping: Decimal,
    /// Discount (none yet: coupons come with the total plugins).
    pub discount: Decimal,
    /// Other fees (none yet).
    pub other_fee: Decimal,
    /// What is paid.
    pub total: Decimal,
}

/// Quotes `lines` in `currency` with the shipping fee `shipping`, already in that currency.
///
/// AI-DLC: unit storefront · story US-LW-order-money-currency-precision
pub fn quote(lines: &[QuoteLine], currency: &Currency, shipping: &Decimal) -> Quote {
    let places = places_of(currency.precision);
    let zero = round_half_away(&Decimal::from(0), places);
    let shipping = round_half_away(shipping, places);
    let priced: Vec<(Decimal, Decimal)> = lines
        .iter()
        .map(|line| {
            let price = round_half_away(&currency.convert(&line.base_price), places);
            let amount = line_amount(&line.qty, &price, places);
            (price, amount)
        })
        .collect();
    let goods: Vec<OrderLine> = lines
        .iter()
        .zip(&priced)
        .map(|(line, (_, amount))| OrderLine {
            subtotal: amount.clone(),
            tax_rate: line.tax_rate.clone(),
        })
        .collect();
    let totals = compute_totals_at(
        &goods,
        &[TotalRow {
            code: "shipping".into(),
            value: shipping.clone(),
        }],
        places,
    );
    Quote {
        lines: priced
            .into_iter()
            .zip(totals.line_taxes)
            .map(|((price, amount), tax)| QuotedLine { price, amount, tax })
            .collect(),
        subtotal: round_half_away(&totals.subtotal, places),
        tax: round_half_away(&totals.tax, places),
        shipping,
        discount: zero.clone(),
        other_fee: zero,
        total: round_half_away(&totals.total, places),
    }
}

/// `amount` as the decimal text pages print, with every decimal of `currency`.
///
/// AI-DLC: unit storefront · story US-storefront-currency-display-precision
pub fn amount_text(currency: &Currency, amount: &Decimal) -> String {
    round_half_away(amount, u32::from(currency.precision)).to_string()
}

#[cfg(test)]
mod tests {
    use gp247_core::kernel::{CurrencyCode, ExchangeRate};

    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    fn currency(rate: &str, precision: u8) -> Currency {
        Currency {
            code: CurrencyCode::parse("EUR").unwrap(),
            name: "Euro".into(),
            symbol: "€".into(),
            precision,
            symbol_first: false,
            thousands: ",".into(),
            exchange_rate: ExchangeRate::parse(rate).unwrap(),
            is_base: false,
        }
    }

    fn line(price: &str, qty: &str, tax: &str) -> QuoteLine {
        QuoteLine {
            base_price: d(price),
            qty: d(qty),
            tax_rate: d(tax),
        }
    }

    #[test]
    fn every_total_is_the_sum_of_the_figures_shown() {
        let two = quote(
            &[line("1.04", "1", "0"), line("1.04", "1", "0")],
            &currency("0.92", 2),
            &d("0"),
        );
        assert_eq!(two.subtotal, d("1.92"));
        let five = quote(&[line("1.03", "5", "0")], &currency("0.92", 2), &d("0"));
        assert_eq!((five.lines[0].price.clone(), five.total), (d("0.95"), d("4.75")));
    }

    #[test]
    fn a_currency_without_decimals_is_quoted_in_whole_units() {
        let yen = quote(
            &[line("19.99", "1", "10"), line("9.99", "1", "10")],
            &currency("150", 0),
            &d("0"),
        );
        let amounts: Vec<String> = yen.lines.iter().map(|l| format!("{}+{}", l.amount, l.tax)).collect();
        assert_eq!(amounts, ["2999+300", "1499+150"]);
        assert_eq!(yen.total, d("4948"));
    }

    #[test]
    fn a_finer_currency_keeps_the_two_decimals_an_order_stores_and_shows_its_own() {
        let dinar = currency("0.3075", 3);
        let quoted = quote(&[line("10", "1", "0")], &dinar, &d("1.2345"));
        assert_eq!(quoted.lines[0].price, d("3.08"));
        assert_eq!(quoted.shipping, d("1.23"));
        assert_eq!(quoted.total, d("4.31"));
        assert_eq!(amount_text(&dinar, &quoted.total), "4.310");
    }

    #[test]
    fn shipping_is_added_once_and_never_taxed() {
        let quoted = quote(&[line("10", "2", "10")], &currency("1", 2), &d("5"));
        assert_eq!((quoted.tax, quoted.total), (d("2.00"), d("27.00")));
        assert_eq!((quoted.discount, quoted.other_fee), (d("0"), d("0")));
    }
}
