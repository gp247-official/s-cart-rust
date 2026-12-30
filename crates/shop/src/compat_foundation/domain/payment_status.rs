//! Balance and payment status of an order (PHP `ShopPaymentStatus::deriveFrom`).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-domain-port-verified

use std::str::FromStr;

use laravel::numeric::Decimal;

/// Half the smallest stored unit (money columns are `numeric(15,2)`); kept as in PHP (Q-B1b-3).
const TOLERANCE: &str = "0.005";

/// Payment status, numbered like the rows of `shop_payment_status` (the one scale for logic).
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentStatus {
    /// Nothing received.
    Unpaid = 1,
    /// Part of the total received.
    Partial = 2,
    /// The total received.
    Paid = 3,
    /// More than the total received (money to give back).
    Refund = 4,
}

impl PaymentStatus {
    /// Row id in `shop_payment_status`.
    pub fn id(self) -> u8 {
        self as u8
    }

    /// Status from what was received and what is still owed, within half a cent.
    ///
    /// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
    pub fn derive(received: &Decimal, balance: &Decimal) -> Self {
        let tolerance = Decimal::from_str(TOLERANCE).expect("tolerance literal");
        if received.abs() < tolerance {
            Self::Unpaid
        } else if *balance < -tolerance.clone() {
            Self::Refund
        } else if balance.abs() < tolerance {
            Self::Paid
        } else {
            Self::Partial
        }
    }
}

/// Amount still owed: `total − received` (negative when overpaid).
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-domain-port-verified
pub fn balance(total: &Decimal, received: &Decimal) -> Decimal {
    total - received
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    #[test]
    fn status_follows_received_and_balance() {
        let status =
            |total: &str, received: &str| PaymentStatus::derive(&d(received), &balance(&d(total), &d(received))).id();
        assert_eq!(status("100", "0"), 1);
        assert_eq!(status("100", "40"), 2);
        assert_eq!(status("100", "100"), 3);
        assert_eq!(status("100", "100.01"), 4);
    }
}
