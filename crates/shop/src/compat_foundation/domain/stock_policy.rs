//! Whether a product is for sale and whether a stock decrement is enforced
//! (PHP `ShopProduct::allowSale`, `updateStock`).
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-stock-zero-not-for-sale
// @aidlc-story US-CMP-atomic-stock-movement

use gp247_core::kernel::DomainError;
use laravel::numeric::Decimal;
use laravel::time::civil::DateTime;

/// Product kind, numbered like `shop_product.kind`.
///
/// AI-DLC: unit compat-foundation · story US-CMP-stock-zero-not-for-sale
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductKind {
    /// A product sold on its own.
    Single = 0,
    /// A product assembled from components; selling it moves the components' stock too.
    Build = 1,
    /// A group that only lists other products; never sold itself.
    Group = 2,
}

impl ProductKind {
    /// Kind from the stored number; unknown numbers are treated as a single product.
    pub fn from_stored(kind: i16) -> Self {
        match kind {
            1 => Self::Build,
            2 => Self::Group,
            _ => Self::Single,
        }
    }
}

/// Store settings that decide sale and stock rules (`product_price`, `product_preorder`,
/// `product_buy_out_of_stock`, `product_stock`), read for the store passed in (Q-B1b-5 ii).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SaleSettings {
    /// Prices are shown; off means nothing is for sale.
    pub show_price: bool,
    /// Products may be ordered before their availability date.
    pub preorder: bool,
    /// Products may be sold beyond the stock on hand.
    pub sell_out_of_stock: bool,
    /// The shop tracks stock at all.
    pub manage_stock: bool,
}

impl SaleSettings {
    /// True when a decrement of `qty` must find that much stock (selling more than is on hand is refused).
    ///
    /// AI-DLC: unit compat-foundation · story US-CMP-atomic-stock-movement
    pub fn enforces_stock(&self, qty: &Decimal) -> bool {
        *qty > Decimal::from(0) && !self.sell_out_of_stock && self.manage_stock
    }
}

/// Decimal places a stock quantity may carry (`shop_product.stock` is `numeric(15,2)`).
const QUANTITY_PLACES: i64 = 2;

/// Checks a quantity to move: positive and with no more decimals than the stock column keeps, so the stored
/// stock and sold figures move by exactly the amount that was checked.
///
/// Errors: [`DomainError::InvalidValue`] for zero, a negative quantity or more than two decimals.
///
/// AI-DLC: unit compat-foundation · story US-CMP-atomic-stock-movement
pub fn check_quantity(qty: &Decimal) -> Result<(), DomainError> {
    if *qty <= Decimal::from(0) {
        return Err(DomainError::invalid("quantity", "must be greater than zero"));
    }
    if qty.normalized().fractional_digit_count() > QUANTITY_PLACES {
        return Err(DomainError::invalid("quantity", "at most two decimal places"));
    }
    Ok(())
}

/// The product facts the sale rule reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductForSale {
    /// Product is switched on.
    pub active: bool,
    /// Stock on hand (`numeric`; may be zero or negative).
    pub stock: Decimal,
    /// Product kind.
    pub kind: ProductKind,
    /// Date the product becomes available, in the shop's stored time; `None` means always.
    pub available_from: Option<DateTime>,
}

/// True when the product can be added to a cart now.
///
/// AI-DLC: unit compat-foundation · story US-CMP-stock-zero-not-for-sale
pub fn is_for_sale(settings: &SaleSettings, product: &ProductForSale, now: DateTime) -> bool {
    if !settings.show_price || !product.active || product.kind == ProductKind::Group {
        return false;
    }
    let available = settings.preorder || product.available_from.is_none_or(|from| now >= from);
    let in_stock = settings.sell_out_of_stock || !settings.manage_stock || product.stock > Decimal::from(0);
    available && in_stock
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> SaleSettings {
        SaleSettings {
            show_price: true,
            preorder: false,
            sell_out_of_stock: false,
            manage_stock: true,
        }
    }

    #[test]
    fn zero_stock_is_not_for_sale_unless_the_shop_allows_it() {
        let now: DateTime = "2026-12-06 12:00:00".parse().unwrap();
        let mut product = ProductForSale {
            active: true,
            stock: "0.00".parse().unwrap(),
            kind: ProductKind::from_stored(0),
            available_from: None,
        };
        assert!(!is_for_sale(&settings(), &product, now));
        assert!(is_for_sale(
            &SaleSettings {
                sell_out_of_stock: true,
                ..settings()
            },
            &product,
            now
        ));
        product.stock = "1".parse().unwrap();
        assert!(is_for_sale(&settings(), &product, now));
        assert_eq!(ProductKind::from_stored(9), ProductKind::Single);
    }

    #[test]
    fn only_a_positive_decrement_on_a_tracked_shop_is_enforced() {
        let one: Decimal = "1".parse().unwrap();
        assert!(settings().enforces_stock(&one));
        assert!(!settings().enforces_stock(&-one.clone()));
        assert!(
            !SaleSettings {
                manage_stock: false,
                ..settings()
            }
            .enforces_stock(&one)
        );
        assert!(
            !SaleSettings {
                sell_out_of_stock: true,
                ..settings()
            }
            .enforces_stock(&one)
        );
    }
}
