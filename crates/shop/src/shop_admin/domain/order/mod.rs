//! Order rules of the shop admin without I/O (ADR-shop-admin-order-service-layer decision 1): statuses and the
//! finalized lock, delete guards, normalized lines, variant encoding, history texts, money and ledger figures.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-adr ADR-shop-admin-order-service-layer

pub mod attributes;
pub mod guards;
pub mod history;
pub mod ledger;
pub mod lines;
pub mod money;
pub mod status;

/// A business refusal of an order operation; each maps to a translation key shown as a toast.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-finalized-lock
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OrderRule {
    /// The order is finalized (canceled, done or refunded): its content cannot change.
    #[error("the order is finalized")]
    Locked,
    /// Leaving Canceled needs stock the shop does not have.
    #[error("not enough stock to reopen the order")]
    ReopenBlockedStock,
    /// A status id that is not in the status table.
    #[error("unknown status")]
    UnknownStatus,
    /// A hand entry dated in a closed accounting period.
    #[error("the accounting period is closed")]
    PeriodClosed,
    /// A refund larger than what was received.
    #[error("the refund exceeds what was received")]
    RefundOverReceived,
    /// The goods are worth more than an order holds ([`lines::MAX_ORDER_AMOUNT`]).
    #[error("the order amount is too large")]
    AmountTooLarge,
    /// The order cannot be deleted (money recorded, goods sent or a shipment running).
    #[error("the order cannot be deleted: {0:?}")]
    DeleteBlocked(guards::DeleteBlock),
}

impl OrderRule {
    /// Translation key of the message.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Locked => "admin.order.locked_no_edit",
            Self::ReopenBlockedStock => "admin.order.reopen_blocked_stock",
            Self::UnknownStatus => "admin.order.status_invalid",
            Self::PeriodClosed => "admin.order.period_closed",
            Self::RefundOverReceived => "admin.order.refund_over_received",
            Self::AmountTooLarge => "admin.order.amount_too_large",
            Self::DeleteBlocked(block) => block.key(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_refusal_has_an_admin_order_key() {
        let rules = [
            OrderRule::Locked,
            OrderRule::ReopenBlockedStock,
            OrderRule::UnknownStatus,
            OrderRule::PeriodClosed,
            OrderRule::RefundOverReceived,
            OrderRule::AmountTooLarge,
            OrderRule::DeleteBlocked(guards::DeleteBlock::HasMoney),
        ];
        for rule in rules {
            assert!(rule.key().starts_with("admin.order."), "{rule:?}");
        }
    }
}
