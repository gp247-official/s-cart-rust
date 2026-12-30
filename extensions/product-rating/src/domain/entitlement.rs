//! Who may write a review of a product (S-Cart PHP `per-order-entitlement`): always a signed-in customer; when the
//! store requires a purchase, one review per qualifying order (cancelled and failed orders do not count, a removed
//! review keeps its order used); otherwise one review per customer and product.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-login-required
// @aidlc-story US-product-rating-require-purchase
// @aidlc-story US-product-rating-per-order-entitlement
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

/// What is known about a customer and a product.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-per-order-entitlement
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntitlementFacts {
    /// A customer is signed in.
    pub signed_in: bool,
    /// The store requires a purchase.
    pub require_purchased: bool,
    /// Qualifying orders of the customer with this product, oldest first.
    pub qualifying_orders: Vec<String>,
    /// Orders already used by a review of this customer and product (removed ones included).
    pub used_orders: Vec<String>,
}

/// The answer.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-per-order-entitlement
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entitlement {
    /// May write a review tied to `order_id` (`""`: no order behind it).
    Allowed {
        /// The order the review spends.
        order_id: String,
    },
    /// Must sign in first.
    LoginRequired,
    /// Has not bought the product.
    NotPurchased,
    /// Already used every purchase (or the one review without order).
    AlreadyReviewed,
}

/// Decides from `facts`.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-per-order-entitlement
pub fn decide(facts: &EntitlementFacts) -> Entitlement {
    if !facts.signed_in {
        return Entitlement::LoginRequired;
    }
    let unused = facts
        .qualifying_orders
        .iter()
        .find(|order| !facts.used_orders.contains(order));
    if !facts.require_purchased {
        // WHY an order first (S-Cart PHP): a buyer's review still carries the purchase badge and each purchase keeps
        // its own review; the one review without an order is for customers with no unused purchase.
        return match unused {
            Some(order) => Entitlement::Allowed {
                order_id: order.clone(),
            },
            None if facts.used_orders.iter().any(String::is_empty) => Entitlement::AlreadyReviewed,
            None => Entitlement::Allowed {
                order_id: String::new(),
            },
        };
    }
    match unused {
        Some(order) => Entitlement::Allowed {
            order_id: order.clone(),
        },
        None if facts.qualifying_orders.is_empty() => Entitlement::NotPurchased,
        None => Entitlement::AlreadyReviewed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(require: bool, qualifying: &[&str], used: &[&str]) -> EntitlementFacts {
        EntitlementFacts {
            signed_in: true,
            require_purchased: require,
            qualifying_orders: qualifying.iter().map(|s| s.to_string()).collect(),
            used_orders: used.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn a_visitor_must_sign_in() {
        assert_eq!(decide(&EntitlementFacts::default()), Entitlement::LoginRequired);
    }

    #[test]
    fn with_a_purchase_required_each_order_gives_one_review_oldest_first() {
        assert_eq!(decide(&facts(true, &[], &[])), Entitlement::NotPurchased);
        assert_eq!(
            decide(&facts(true, &["O-1", "O-2"], &[])),
            Entitlement::Allowed { order_id: "O-1".into() }
        );
        assert_eq!(
            decide(&facts(true, &["O-1", "O-2"], &["O-1"])),
            Entitlement::Allowed { order_id: "O-2".into() }
        );
        assert_eq!(decide(&facts(true, &["O-1"], &["O-1"])), Entitlement::AlreadyReviewed);
        assert_eq!(
            decide(&facts(true, &["O-1"], &[""])),
            Entitlement::Allowed { order_id: "O-1".into() },
            "a review written while no purchase was required does not spend an order"
        );
    }

    #[test]
    fn without_a_purchase_required_one_review_per_customer_and_product() {
        assert_eq!(
            decide(&facts(false, &[], &[])),
            Entitlement::Allowed {
                order_id: String::new()
            }
        );
        assert_eq!(
            decide(&facts(false, &[], &["O-1"])),
            Entitlement::Allowed {
                order_id: String::new()
            }
        );
        assert_eq!(decide(&facts(false, &[], &[""])), Entitlement::AlreadyReviewed);
        assert_eq!(
            decide(&facts(false, &["O-1"], &[""])),
            Entitlement::Allowed { order_id: "O-1".into() },
            "an unused purchase is spent first, as in S-Cart PHP"
        );
        assert_eq!(
            decide(&facts(false, &["O-1"], &["O-1", ""])),
            Entitlement::AlreadyReviewed
        );
    }
}
