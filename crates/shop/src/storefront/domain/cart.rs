//! The shopper's cart as the session keeps it: which product, which attribute options, how many — never names or
//! prices, which are read again from the database at every view (ADR-storefront-session-cart,
//! ADR-storefront-effective-price-and-cart-line).
// @aidlc-unit storefront
// @aidlc-story US-LW-cart-qty-positive
// @aidlc-story US-LW-attribute-slug-order
// @aidlc-story US-LW-004
// @aidlc-adr ADR-storefront-session-cart
// @aidlc-adr ADR-storefront-effective-price-and-cart-line

use std::collections::BTreeMap;

use laravel::numeric::Decimal;
use serde::{Deserialize, Serialize};

/// Version of the session layout; a cart of another version is dropped.
pub const CART_VERSION: u32 = 1;
/// Most lines a cart holds.
pub const MAX_LINES: usize = 200;
/// Largest quantity of one line (fits `numeric(15,2)` order columns with room for totals).
pub const MAX_QUANTITY: i64 = 100_000;
/// Decimal places a quantity may have when decimal quantities are on.
const QUANTITY_PLACES: i64 = 2;

/// Why the cart refused a change; each maps to a translated message.
///
/// AI-DLC: unit storefront · story US-LW-cart-qty-positive
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CartRule {
    /// Quantity zero, negative or with too many decimals.
    #[error("the quantity must be greater than zero")]
    InvalidQuantity,
    /// A fraction while decimal quantities are off.
    #[error("the quantity must be a whole number")]
    WholeNumberRequired,
    /// An option that is not one of the product's.
    #[error("an option does not belong to this product")]
    UnknownOption,
    /// An attribute group of the product left without a choice.
    #[error("an option of the product was not chosen")]
    MissingOption,
    /// The cart is full.
    #[error("the cart holds too many lines")]
    TooManyLines,
    /// The line is not in the cart.
    #[error("the line is not in the cart")]
    UnknownLine,
}

/// Checks a quantity: positive, at most two decimals, whole when decimal quantities are off.
///
/// # Errors
///
/// [`CartRule::InvalidQuantity`] or [`CartRule::WholeNumberRequired`].
///
/// AI-DLC: unit storefront · story US-LW-cart-qty-positive
pub fn check_quantity(qty: &Decimal, decimals_allowed: bool) -> Result<(), CartRule> {
    if *qty <= Decimal::from(0)
        || *qty > Decimal::from(MAX_QUANTITY)
        || qty.normalized().fractional_digit_count() > QUANTITY_PLACES
    {
        return Err(CartRule::InvalidQuantity);
    }
    if !decimals_allowed && !qty.normalized().is_integer() {
        return Err(CartRule::WholeNumberRequired);
    }
    Ok(())
}

/// The options of a product: attribute group id → option (attribute row) ids.
pub type ProductOptions = BTreeMap<String, Vec<String>>;
/// The options a shopper chose: attribute group id → option id.
pub type ChosenOptions = BTreeMap<String, String>;

/// Checks the chosen options against the product's: one option of every group, each belonging to that group.
///
/// # Errors
///
/// [`CartRule::UnknownOption`] for an option or group the product does not have; [`CartRule::MissingOption`] when a
/// group of the product has no choice.
///
/// AI-DLC: unit storefront · story US-LW-attribute-slug-order
pub fn canonicalize(product: &ProductOptions, chosen: &ChosenOptions) -> Result<ChosenOptions, CartRule> {
    for (group, option) in chosen {
        if !product.get(group).is_some_and(|options| options.contains(option)) {
            return Err(CartRule::UnknownOption);
        }
    }
    if product.keys().any(|group| !chosen.contains_key(group)) {
        return Err(CartRule::MissingOption);
    }
    Ok(chosen.clone())
}

/// One line of the cart.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CartLine {
    /// Product id.
    pub product_id: String,
    /// Chosen options, checked with [`canonicalize`].
    pub options: ChosenOptions,
    /// Quantity.
    pub qty: Decimal,
    /// Store of the product.
    pub store_id: String,
}

impl CartLine {
    /// Key of the line: the product and its options, so the same choice adds up on one line.
    ///
    /// AI-DLC: unit storefront · story US-LW-004
    pub fn key(&self) -> String {
        let mut key = self.product_id.clone();
        for (group, option) in &self.options {
            key.push('|');
            key.push_str(group);
            key.push(':');
            key.push_str(option);
        }
        key
    }
}

/// The cart kept in the session.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cart {
    /// Layout version.
    pub version: u32,
    /// Lines by key, in key order.
    pub lines: BTreeMap<String, CartLine>,
}

impl Default for Cart {
    fn default() -> Self {
        Self {
            version: CART_VERSION,
            lines: BTreeMap::new(),
        }
    }
}

impl Cart {
    /// Adds `line`; the same product and options add up on one line.
    ///
    /// # Errors
    ///
    /// [`CartRule::TooManyLines`] when a new line would pass [`MAX_LINES`].
    ///
    /// AI-DLC: unit storefront · story US-LW-004
    pub fn add(&mut self, line: CartLine) -> Result<String, CartRule> {
        let key = line.key();
        let full = self.lines.len() >= MAX_LINES;
        match self.lines.get_mut(&key) {
            Some(existing) if existing.qty.clone() + &line.qty > Decimal::from(MAX_QUANTITY) => {
                return Err(CartRule::InvalidQuantity);
            }
            Some(existing) => existing.qty += line.qty,
            None if full => return Err(CartRule::TooManyLines),
            None => {
                self.lines.insert(key.clone(), line);
            }
        }
        Ok(key)
    }

    /// Sets the quantity of line `key`; zero or less removes the line.
    ///
    /// # Errors
    ///
    /// [`CartRule::UnknownLine`] when the cart has no such line.
    ///
    /// AI-DLC: unit storefront · story US-LW-cart-qty-positive
    pub fn set_quantity(&mut self, key: &str, qty: Decimal) -> Result<(), CartRule> {
        if qty <= Decimal::from(0) {
            self.lines.remove(key).ok_or(CartRule::UnknownLine)?;
            return Ok(());
        }
        let line = self.lines.get_mut(key).ok_or(CartRule::UnknownLine)?;
        line.qty = qty;
        Ok(())
    }

    /// Removes line `key`; a missing line changes nothing.
    pub fn remove(&mut self, key: &str) {
        self.lines.remove(key);
    }

    /// Total quantity of every line.
    pub fn count(&self) -> Decimal {
        self.lines.values().map(|line| line.qty.clone()).sum()
    }
}

/// Two carts joined.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Joined {
    /// The cart with the lines of both.
    pub cart: Cart,
    /// Lines left out: a quantity no cart accepts, or no room left.
    pub left_out: usize,
}

/// Joins the cart a customer saved with the one of their session: the same product and options add up (at most
/// [`MAX_QUANTITY`]); broken lines are left out, never an error.
///
/// AI-DLC: unit storefront · story US-LW-cart-qty-positive
pub fn merge(saved: Cart, session: Cart) -> Joined {
    let mut joined = Joined::default();
    for mut line in saved.lines.into_values().chain(session.lines.into_values()) {
        if check_quantity(&line.qty, true).is_err() {
            joined.left_out += 1;
            continue;
        }
        if let Some(existing) = joined.cart.lines.get(&line.key()) {
            let room = Decimal::from(MAX_QUANTITY) - &existing.qty;
            if line.qty > room {
                line.qty = room;
            }
        }
        if joined.cart.add(line).is_err() {
            joined.left_out += 1;
        }
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(product: &str, qty: &str) -> CartLine {
        CartLine {
            product_id: product.into(),
            options: ChosenOptions::new(),
            qty: qty.parse().unwrap(),
            store_id: "1".into(),
        }
    }

    fn cart(lines: &[CartLine]) -> Cart {
        Cart {
            lines: lines.iter().map(|line| (line.key(), line.clone())).collect(),
            ..Cart::default()
        }
    }

    #[test]
    fn joining_two_carts_adds_the_same_choice_up_and_leaves_broken_lines_out() {
        let saved = cart(&[plain("A", "2"), plain("B", "-1"), plain("D", "99999")]);
        let session = cart(&[plain("A", "1"), plain("C", "3"), plain("D", "5")]);

        let joined = merge(saved, session);

        assert_eq!(joined.left_out, 1);
        let quantities: Vec<(String, String)> = joined
            .cart
            .lines
            .values()
            .map(|line| (line.product_id.clone(), line.qty.normalized().to_string()))
            .collect();
        let expected = [("A", "3"), ("C", "3"), ("D", "100000")].map(|(id, qty)| (id.to_string(), qty.to_string()));
        assert_eq!(quantities, expected);
    }

    fn decimal(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    fn line(product: &str, options: &[(&str, &str)], qty: &str) -> CartLine {
        CartLine {
            product_id: product.into(),
            options: options.iter().map(|(g, o)| (g.to_string(), o.to_string())).collect(),
            qty: decimal(qty),
            store_id: "1".into(),
        }
    }

    #[test]
    fn quantities_must_be_positive_and_whole_unless_decimals_are_on() {
        assert_eq!(check_quantity(&decimal("0"), true), Err(CartRule::InvalidQuantity));
        assert_eq!(check_quantity(&decimal("-1"), true), Err(CartRule::InvalidQuantity));
        assert_eq!(
            check_quantity(&decimal("1.5"), false),
            Err(CartRule::WholeNumberRequired)
        );
        assert_eq!(check_quantity(&decimal("1.005"), true), Err(CartRule::InvalidQuantity));
        assert_eq!(check_quantity(&decimal("1.50"), true), Ok(()));
        assert_eq!(check_quantity(&decimal("2.00"), false), Ok(()));
        assert_eq!(check_quantity(&decimal("1e1000"), true), Err(CartRule::InvalidQuantity));
    }

    #[test]
    fn options_must_be_the_products_and_complete() {
        let product: ProductOptions = [("1".to_string(), vec!["10".to_string(), "11".to_string()])].into();
        let chosen = |pairs: &[(&str, &str)]| -> ChosenOptions {
            pairs.iter().map(|(g, o)| (g.to_string(), o.to_string())).collect()
        };
        assert!(canonicalize(&product, &chosen(&[("1", "11")])).is_ok());
        assert_eq!(
            canonicalize(&product, &chosen(&[("1", "99")])),
            Err(CartRule::UnknownOption)
        );
        assert_eq!(
            canonicalize(&product, &chosen(&[("2", "10")])),
            Err(CartRule::UnknownOption)
        );
        assert_eq!(canonicalize(&product, &chosen(&[])), Err(CartRule::MissingOption));
    }

    #[test]
    fn the_same_choice_adds_up_and_zero_removes() {
        let mut cart = Cart::default();
        let key = cart.add(line("p1", &[("1", "10")], "1")).unwrap();
        cart.add(line("p1", &[("1", "10")], "2")).unwrap();
        cart.add(line("p1", &[("1", "11")], "1")).unwrap();
        assert_eq!(cart.lines.len(), 2);
        assert_eq!(cart.count(), decimal("4"));
        cart.set_quantity(&key, decimal("0")).unwrap();
        assert_eq!(cart.lines.len(), 1);
        assert_eq!(cart.set_quantity("missing", decimal("1")), Err(CartRule::UnknownLine));
        cart.remove("missing");
    }

    #[test]
    fn a_full_cart_refuses_new_lines() {
        let mut cart = Cart::default();
        for index in 0..MAX_LINES {
            cart.add(line(&format!("p{index}"), &[], "1")).unwrap();
        }
        assert_eq!(cart.add(line("extra", &[], "1")), Err(CartRule::TooManyLines));
        assert!(cart.add(line("p0", &[], "1")).is_ok());
        assert_eq!(cart.add(line("p0", &[], "100000")), Err(CartRule::InvalidQuantity));
    }
}
