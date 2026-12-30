//! Figures of the order payment ledger (ADR-shop-admin-order-payment-ledger-seam, domain model `shop_order-payment-ledger`):
//! every line holds a positive amount and its meaning in `type`; what was received is derived from the lines only, and
//! the payment status from the money only — nobody sets them by hand.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-payment-ledger
// @aidlc-story US-SADM-money-sign-convention
// @aidlc-story US-SADM-payment-status-float-tolerance
// @aidlc-adr ADR-shop-admin-order-payment-ledger-seam

use gp247_core::kernel::money::round_half_away;
use laravel::numeric::Decimal;

use super::OrderRule;
use crate::compat_foundation::domain::payment_status::PaymentStatus;

/// Largest amount one ledger line takes.
pub const MAX_AMOUNT: i64 = 500_000_000_000;

/// Kind of a ledger line (`gp247_shop_order_transaction.type`).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// Money in.
    Payment,
    /// Money given back.
    Refund,
}

impl EntryKind {
    /// Stored value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Payment => "payment",
            Self::Refund => "refund",
        }
    }
}

/// Why an amount was refused.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmountProblem {
    /// Zero, negative, too large or with more than two decimals.
    Invalid,
}

/// Checks the amount of a ledger line: above zero, at most two decimals.
///
/// # Errors
///
/// [`AmountProblem::Invalid`].
pub fn check_amount(amount: &Decimal) -> Result<(), AmountProblem> {
    if *amount <= Decimal::from(0)
        || *amount > Decimal::from(MAX_AMOUNT)
        || amount.normalized().fractional_digit_count() > 2
    {
        Err(AmountProblem::Invalid)
    } else {
        Ok(())
    }
}

/// Refuses a refund entered by hand above what was received (DO6); gateway and carrier refunds are not capped.
///
/// # Errors
///
/// [`OrderRule::RefundOverReceived`].
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
pub fn check_manual_refund(amount: &Decimal, received: &Decimal) -> Result<(), OrderRule> {
    if amount > received {
        Err(OrderRule::RefundOverReceived)
    } else {
        Ok(())
    }
}

/// The base-currency amount of a line, fixed when it is written: `round(amount / rate, 2)` (rate 1 when unknown).
pub fn amount_base(amount: &Decimal, exchange_rate: &Decimal) -> Decimal {
    if *exchange_rate <= Decimal::from(0) {
        return amount.clone();
    }
    round_half_away(&(amount.clone() / exchange_rate), 2)
}

/// Money of an order derived from its ledger.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    /// Net received: payments − refunds.
    pub received: Decimal,
    /// Still owed: total − received.
    pub balance: Decimal,
    /// Payment status id.
    pub payment_status: i32,
}

/// What an order of `total` has received from `payments` and `refunds`, and its payment status.
///
/// AI-DLC: unit shop-admin · story US-SADM-payment-status-float-tolerance
pub fn settle(total: &Decimal, payments: &Decimal, refunds: &Decimal) -> Settled {
    let received = payments.clone() - refunds;
    let balance = total.clone() - &received;
    let payment_status = i32::from(PaymentStatus::derive(&received, &balance).id());
    Settled {
        received,
        balance,
        payment_status,
    }
}

/// A COD `amount` as `(recorded, excess)`: what the order still owes is recorded, the rest is not.
///
/// AI-DLC: unit shop-admin · story US-shop-shipping-cod
pub fn cod_split(amount: &Decimal, total: &Decimal, received: &Decimal) -> (Decimal, Decimal) {
    let zero = Decimal::from(0);
    let owed = (total.clone() - received).max(zero);
    let recorded = amount.clone().min(owed);
    let excess = amount.clone() - &recorded;
    (recorded, excess)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    #[test]
    fn amounts_are_positive_with_two_decimals_at_most() {
        assert_eq!(check_amount(&d("10.5")), Ok(()));
        for bad in ["0", "-1", "1.005", "500000000001"] {
            assert_eq!(check_amount(&d(bad)), Err(AmountProblem::Invalid), "{bad}");
        }
    }

    #[test]
    fn cod_pays_what_is_owed_and_no_more() {
        let split = |amount: &str, received: &str| cod_split(&d(amount), &d("100"), &d(received));
        assert_eq!(split("60", "0"), (d("60"), d("0")));
        assert_eq!(split("100", "30"), (d("70"), d("30")));
        assert_eq!(split("100", "100"), (d("0"), d("100")));
        assert_eq!(split("100", "120"), (d("0"), d("100")));
    }

    #[test]
    fn a_hand_refund_cannot_exceed_what_was_received() {
        assert_eq!(check_manual_refund(&d("5"), &d("5")), Ok(()));
        assert_eq!(
            check_manual_refund(&d("5.01"), &d("5")),
            Err(OrderRule::RefundOverReceived)
        );
    }

    #[test]
    fn the_base_amount_is_fixed_at_the_rate_of_the_order() {
        assert_eq!(amount_base(&d("25000"), &d("25000")), d("1"));
        assert_eq!(amount_base(&d("10"), &d("0")), d("10"));
        assert_eq!(amount_base(&d("1"), &d("3")), d("0.33"));
    }

    #[test]
    fn received_and_status_come_from_the_lines() {
        let partial = settle(&d("100"), &d("60"), &d("10"));
        assert_eq!(
            (partial.received, partial.balance, partial.payment_status),
            (d("50"), d("50"), 2)
        );
        assert_eq!(settle(&d("100"), &d("100"), &d("0")).payment_status, 3);
        assert_eq!(settle(&d("100"), &d("0"), &d("0")).payment_status, 1);
        assert_eq!(settle(&d("100"), &d("120"), &d("0")).payment_status, 4);
        assert_eq!(
            settle(&d("100"), &d("50"), &d("50")).payment_status,
            1,
            "refunded in full = unpaid"
        );
    }
}
