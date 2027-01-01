//! Whose cart a request is about, and the secrets an application holds for a shopper without an account.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-guest-cart-token
// @aidlc-story US-api-commerce-place-order
// @aidlc-story US-api-commerce-payment-status

use gp247_core::compat_foundation::application::keyed_mac::{keyed_mac, keyed_mac_matches};

use crate::payment_request::application::digest::sha256_hex;

/// Length of a cart token: letters and digits worth 256 bits.
const TOKEN_LENGTH: usize = 43;
/// What the identifier of a guest's cart starts with.
pub const GUEST: &str = "guest:";
/// Characters of an order's one-time token, as long as the one a page makes.
const ORDER_TOKEN_LENGTH: usize = 40;
/// Shortest and longest `Idempotency-Key`.
const KEY_LENGTH: std::ops::RangeInclusive<usize> = 8..=255;
/// Purpose of the code that opens an order to a guest.
const ORDER_ACCESS: &str = "api-order-access";

/// The owner of a cart.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-view
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CartOwner {
    /// A customer, by id: the cart the site keeps for them too.
    Customer(String),
    /// A guest, by the digest of their cart token.
    Guest(String),
}

impl CartOwner {
    /// The guest holding `token`; `None` when it has not the shape of one.
    pub fn guest(token: &str) -> Option<Self> {
        let shaped =
            token.len() == TOKEN_LENGTH && token.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
        shaped.then(|| Self::Guest(sha256_hex(token)))
    }

    /// A guest nobody knows yet, with the token that is told once.
    pub fn new_guest() -> (Self, String) {
        let token = laravel::str::random(TOKEN_LENGTH);
        (Self::Guest(sha256_hex(&token)), token)
    }

    /// `identifier` of the owner's rows. The token itself is never stored.
    pub fn identifier(&self) -> String {
        match self {
            Self::Customer(id) => id.clone(),
            Self::Guest(digest) => format!("{GUEST}{digest}"),
        }
    }

    /// Whether nobody is signed in.
    pub const fn is_guest(&self) -> bool {
        matches!(self, Self::Guest(_))
    }

    /// One-time token of the order that `key` makes for this owner: two owners may send the same key.
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-place-order
    pub fn order_token(&self, key: &str) -> String {
        let scope = match self {
            Self::Customer(id) => format!("customer:{id}"),
            Self::Guest(digest) => format!("{GUEST}{digest}"),
        };
        sha256_hex(&format!("{scope}\n{key}"))
            .chars()
            .take(ORDER_TOKEN_LENGTH)
            .collect()
    }
}

/// Whether `key` can be an `Idempotency-Key`: printable characters, long enough to be unique.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-place-order
pub fn is_order_key(key: &str) -> bool {
    KEY_LENGTH.contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic())
}

/// The code that lets a guest read what became of order `id`, and nothing else. It is computed again, not stored.
///
/// # Errors
///
/// No valid `APP_KEY`.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-payment-status
pub fn order_access(id: &str) -> laravel::Result<String> {
    keyed_mac(ORDER_ACCESS, &[id])
}

/// Whether `code` opens order `id`.
///
/// # Errors
///
/// No valid `APP_KEY`.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-payment-status
pub fn opens_order(id: &str, code: &str) -> laravel::Result<bool> {
    keyed_mac_matches(ORDER_ACCESS, &[id], code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cart_token_is_recognized_by_its_shape_and_never_stored() {
        let (owner, token) = CartOwner::new_guest();
        assert_eq!(CartOwner::guest(&token), Some(owner.clone()));
        assert!(!owner.identifier().contains(&token) && owner.identifier().len() <= 100);
        for wrong in ["", "short", &"x".repeat(44), &format!("{}'", "x".repeat(42))] {
            assert_eq!(CartOwner::guest(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_same_key_makes_another_order_for_another_owner() {
        let (ana, bob) = (CartOwner::Customer("C-1".into()), CartOwner::Customer("C-2".into()));
        assert_eq!(ana.order_token("key-0001"), ana.order_token("key-0001"));
        assert_ne!(ana.order_token("key-0001"), bob.order_token("key-0001"));
        assert_ne!(ana.order_token("key-0001"), ana.order_token("key-0002"));
        assert_eq!(ana.order_token("key-0001").len(), 40);
    }

    #[test]
    fn a_key_is_printable_and_long_enough() {
        assert!(is_order_key("8f14e45f-ceea") && is_order_key(&"k".repeat(255)));
        for wrong in [
            "",
            "1234567",
            "with space",
            "tab\tbed00",
            "khoá-đặt-đơn",
            &"k".repeat(256),
        ] {
            assert!(!is_order_key(wrong), "{wrong}");
        }
    }
}
