//! Order lines as the services write them (ADR-shop-admin-order-service-layer decision 1, DO4): a line cannot be built
//! without a product and a name, with a quantity that is not positive or a negative price (S-Cart PHP guards these
//! in a model hook and leaves the admin create form unvalidated).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-line-integrity
// @aidlc-story US-SADM-order-create-line-normalization
// @aidlc-adr ADR-shop-admin-order-service-layer
// @aidlc-adr ADR-shop-admin-order-php-deviations

use gp247_core::kernel::money::round_half_away;
use laravel::numeric::Decimal;

/// Largest quantity or price an order line takes (fits `numeric(15,2)` with room for totals).
pub const MAX_AMOUNT: i64 = 1_000_000_000;
/// Decimal places of a quantity when decimal quantities are on.
const QUANTITY_PLACES: i64 = 2;
/// Decimal places of a price.
const PRICE_PLACES: i64 = 2;
/// Largest tax rate in percent.
const MAX_TAX_RATE: i64 = 1000;
/// Most the goods of an order may be worth: with the largest tax and fees the total still fits its column.
pub const MAX_ORDER_AMOUNT: i64 = 500_000_000_000;

/// Why a line was refused; the field and rule of the form error.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-line-integrity
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineProblem {
    /// No product.
    ProductMissing,
    /// No name.
    NameMissing,
    /// Quantity zero, negative, too large or with too many decimals.
    QuantityInvalid,
    /// A fraction while decimal quantities are off.
    QuantityWhole,
    /// Price negative, too large or with more than two decimals.
    PriceInvalid,
    /// Tax rate negative or above 1000 %.
    TaxInvalid,
    /// Quantity × price above what an order holds.
    AmountTooLarge,
}

impl LineProblem {
    /// Field of the line the problem is about.
    pub fn field(self) -> &'static str {
        match self {
            Self::ProductMissing => "product_id",
            Self::NameMissing => "name",
            Self::QuantityInvalid | Self::QuantityWhole => "qty",
            Self::PriceInvalid | Self::AmountTooLarge => "price",
            Self::TaxInvalid => "tax",
        }
    }
}

/// Checks a quantity: above zero, at most two decimals, whole when `decimals` is off (`product_qty_decimal`).
///
/// # Errors
///
/// [`LineProblem::QuantityInvalid`] or [`LineProblem::QuantityWhole`].
///
/// AI-DLC: unit shop-admin · story US-SADM-order-line-integrity
pub fn check_quantity(qty: &Decimal, decimals: bool) -> Result<(), LineProblem> {
    if *qty <= Decimal::from(0)
        || *qty > Decimal::from(MAX_AMOUNT)
        || qty.normalized().fractional_digit_count() > QUANTITY_PLACES
    {
        return Err(LineProblem::QuantityInvalid);
    }
    if !decimals && !qty.normalized().is_integer() {
        return Err(LineProblem::QuantityWhole);
    }
    Ok(())
}

/// Checks a unit price: zero or more, at most two decimals.
///
/// # Errors
///
/// [`LineProblem::PriceInvalid`].
pub fn check_price(price: &Decimal) -> Result<(), LineProblem> {
    if *price < Decimal::from(0)
        || *price > Decimal::from(MAX_ORDER_AMOUNT)
        || price.normalized().fractional_digit_count() > PRICE_PLACES
    {
        Err(LineProblem::PriceInvalid)
    } else {
        Ok(())
    }
}

/// Checks what a line is worth, `qty × price`.
///
/// # Errors
///
/// [`LineProblem::AmountTooLarge`].
pub fn check_amount(qty: &Decimal, price: &Decimal) -> Result<(), LineProblem> {
    if qty.clone() * price > Decimal::from(MAX_ORDER_AMOUNT) {
        Err(LineProblem::AmountTooLarge)
    } else {
        Ok(())
    }
}

/// Checks a tax rate in percent.
///
/// # Errors
///
/// [`LineProblem::TaxInvalid`].
pub fn check_tax_rate(rate: &Decimal) -> Result<(), LineProblem> {
    if *rate < Decimal::from(0) || *rate > Decimal::from(MAX_TAX_RATE) {
        Err(LineProblem::TaxInvalid)
    } else {
        Ok(())
    }
}

/// A line ready to be written.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-create-line-normalization
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLine {
    /// Product id (snapshot).
    pub product_id: String,
    /// Name shown on the order (snapshot).
    pub name: String,
    /// SKU (snapshot).
    pub sku: String,
    /// Quantity.
    pub qty: Decimal,
    /// Effective unit price, options included, order currency.
    pub price: Decimal,
    /// Tax rate in percent fixed on the line.
    pub tax_rate: Decimal,
    /// Stored options (`[]` when none).
    pub attribute: String,
}

impl OrderLine {
    /// Builds a line, refusing what S-Cart PHP's model guard and the admin rules refuse.
    ///
    /// # Errors
    ///
    /// The first problem found, in field order.
    ///
    /// AI-DLC: unit shop-admin · story US-SADM-order-line-integrity
    #[allow(clippy::too_many_arguments)] // WHY: each argument is one column of the line; a struct would only rename them.
    pub fn new(
        product_id: &str,
        name: &str,
        sku: &str,
        qty: Decimal,
        price: Decimal,
        tax_rate: Decimal,
        attribute: String,
        decimals: bool,
    ) -> Result<Self, LineProblem> {
        if product_id.trim().is_empty() || product_id.trim() == "0" {
            return Err(LineProblem::ProductMissing);
        }
        if name.trim().is_empty() {
            return Err(LineProblem::NameMissing);
        }
        check_quantity(&qty, decimals)?;
        check_price(&price)?;
        check_tax_rate(&tax_rate)?;
        check_amount(&qty, &price)?;
        Ok(Self {
            product_id: product_id.trim().to_string(),
            name: name.trim().to_string(),
            sku: sku.trim().to_string(),
            qty,
            price,
            tax_rate,
            attribute,
        })
    }

    /// Line amount without tax: `qty × price`, rounded to `places` decimals.
    pub fn subtotal(&self, places: u32) -> Decimal {
        line_amount(&self.qty, &self.price, places)
    }
}

/// What `qty` units at `price` are worth, rounded to `places` decimals.
///
/// AI-DLC: unit shop-admin · story US-LW-order-money-currency-precision
pub fn line_amount(qty: &Decimal, price: &Decimal, places: u32) -> Decimal {
    round_half_away(&(qty.clone() * price), places)
}

/// The rate of a tax amount typed for a line (S-Cart PHP `rateFromTypedTax`): `round(tax / base × 100, 4)`, zero when
/// the base is not positive. The column keeps four decimals; with fewer, the tax counted back from the rate is not the one typed.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-create-line-normalization
pub fn rate_from_tax(tax: &Decimal, base: &Decimal) -> Decimal {
    if *base <= Decimal::from(0) {
        return Decimal::from(0);
    }
    round_half_away(&(tax.clone() / base * Decimal::from(100)), 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    fn line(product: &str, name: &str, qty: &str, price: &str) -> Result<OrderLine, LineProblem> {
        OrderLine::new(product, name, "SKU", d(qty), d(price), d("10"), "[]".into(), false)
    }

    #[test]
    fn a_line_needs_a_product_and_a_name() {
        assert_eq!(line("", "Shirt", "1", "5"), Err(LineProblem::ProductMissing));
        assert_eq!(line("0", "Shirt", "1", "5"), Err(LineProblem::ProductMissing));
        assert_eq!(line("PRD1", " ", "1", "5"), Err(LineProblem::NameMissing));
    }

    #[test]
    fn quantities_are_positive_and_whole_unless_decimals_are_on() {
        assert_eq!(line("PRD1", "Shirt", "0", "5"), Err(LineProblem::QuantityInvalid));
        assert_eq!(line("PRD1", "Shirt", "-2", "5"), Err(LineProblem::QuantityInvalid));
        assert_eq!(line("PRD1", "Shirt", "1.5", "5"), Err(LineProblem::QuantityWhole));
        assert_eq!(check_quantity(&d("1.5"), true), Ok(()));
        assert_eq!(check_quantity(&d("1.555"), true), Err(LineProblem::QuantityInvalid));
    }

    #[test]
    fn prices_and_rates_are_not_negative() {
        assert_eq!(line("PRD1", "Shirt", "1", "-1"), Err(LineProblem::PriceInvalid));
        assert_eq!(line("PRD1", "Shirt", "1", "1.234"), Err(LineProblem::PriceInvalid));
        assert_eq!(check_tax_rate(&d("-1")), Err(LineProblem::TaxInvalid));
        assert_eq!(LineProblem::QuantityWhole.field(), "qty");
    }

    #[test]
    fn every_problem_names_its_field() {
        let all = [
            (LineProblem::ProductMissing, "product_id"),
            (LineProblem::NameMissing, "name"),
            (LineProblem::QuantityInvalid, "qty"),
            (LineProblem::QuantityWhole, "qty"),
            (LineProblem::PriceInvalid, "price"),
            (LineProblem::TaxInvalid, "tax"),
            (LineProblem::AmountTooLarge, "price"),
        ];
        for (problem, field) in all {
            assert_eq!(problem.field(), field, "{problem:?}");
        }
        assert_eq!(
            OrderLine::new("PRD1", "Shirt", "S", d("1"), d("1"), d("1001"), "[]".into(), false),
            Err(LineProblem::TaxInvalid)
        );
        assert_eq!(
            line("PRD1", "Shirt", "100000", "100000000"),
            Err(LineProblem::AmountTooLarge),
            "each figure fits, their product does not"
        );
    }

    #[test]
    fn the_line_subtotal_excludes_tax() {
        let l = line("PRD1", "Shirt", "3", "19.99").unwrap();
        assert_eq!(l.subtotal(2), d("59.97"));
        assert_eq!(l.subtotal(0), d("60"));
    }

    #[test]
    fn a_typed_tax_amount_gives_its_rate() {
        assert_eq!(rate_from_tax(&d("5"), &d("50")), d("10"));
        assert_eq!(rate_from_tax(&d("1"), &d("3")), d("33.3333"));
        assert_eq!(rate_from_tax(&d("5"), &d("0")), d("0"));
    }
}
