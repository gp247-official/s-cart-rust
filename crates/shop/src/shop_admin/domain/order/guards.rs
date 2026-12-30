//! Guards of the order lifecycle (ADR-shop-admin-order-lifecycle-guards): the finalized lock, checked by the services
//! and not only by the screen, and why an order may not be deleted.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-finalized-lock
// @aidlc-story US-SADM-order-delete-money-guard
// @aidlc-story US-SADM-order-cancel-restock
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards

use laravel::numeric::Decimal;

use super::OrderRule;
use super::status::{is_locked, shipping};

/// Why an order cannot be deleted.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-delete-money-guard
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteBlock {
    /// Money was received or a payment line exists (even soft-deleted).
    HasMoney,
    /// The goods left the shop (shipping status sending or delivered).
    HasShipped,
    /// A shipment of the order is still running at a carrier (DO10).
    ActiveShipment,
    /// A payment request of the order is still open: money could arrive for an order that no longer exists.
    OpenPaymentRequest,
    /// The payer was sent to a gateway lately: money may still arrive, even for a request closed since.
    PayerAtGateway,
}

impl DeleteBlock {
    /// Translation key of the message (it suggests canceling instead).
    pub fn key(self) -> &'static str {
        match self {
            Self::HasMoney => "admin.order.delete_blocked_has_money",
            Self::HasShipped => "admin.order.delete_blocked_has_shipped",
            Self::ActiveShipment => "admin.order.delete_blocked_active_shipment",
            Self::OpenPaymentRequest => "admin.order.delete_blocked_open_payment_request",
            Self::PayerAtGateway => "admin.order.delete_blocked_payer_at_gateway",
        }
    }
}

/// What the delete guard reads about an order.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-delete-money-guard
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteFacts {
    /// Money received (net).
    pub received: Decimal,
    /// Payment lines of the order, soft-deleted included.
    pub ledger_lines: i64,
    /// Shipping status.
    pub shipping_status: i32,
    /// Shipments of the order not canceled and not finished.
    pub active_shipments: i64,
    /// Payment requests of the order still open.
    pub open_requests: i64,
    /// Whether a payer was sent to a gateway for it lately.
    pub payer_at_gateway: bool,
}

/// The first reason the order may not be deleted, or `None` (S-Cart PHP `deleteBlockReason`, plus DO10).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-delete-money-guard
pub fn delete_block(facts: &DeleteFacts) -> Option<DeleteBlock> {
    if !facts.received.is_zero() || facts.ledger_lines > 0 {
        Some(DeleteBlock::HasMoney)
    } else if shipping::goods_have_left(facts.shipping_status) {
        Some(DeleteBlock::HasShipped)
    } else if facts.active_shipments > 0 {
        Some(DeleteBlock::ActiveShipment)
    } else if facts.open_requests > 0 {
        Some(DeleteBlock::OpenPaymentRequest)
    } else if facts.payer_at_gateway {
        Some(DeleteBlock::PayerAtGateway)
    } else {
        None
    }
}

/// Refuses to change the content of a finalized order (DO2: checked by the services).
///
/// # Errors
///
/// [`OrderRule::Locked`] when `status` is canceled, done or refunded.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-finalized-lock
pub fn ensure_editable(status: i32) -> Result<(), OrderRule> {
    if is_locked(status) {
        Err(OrderRule::Locked)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(received: &str, lines: i64, shipping: i32, active: i64) -> DeleteFacts {
        DeleteFacts {
            received: received.parse().unwrap(),
            ledger_lines: lines,
            shipping_status: shipping,
            active_shipments: active,
            open_requests: 0,
            payer_at_gateway: false,
        }
    }

    #[test]
    fn money_blocks_a_delete_even_when_the_net_is_zero() {
        assert_eq!(delete_block(&facts("10", 0, 1, 0)), Some(DeleteBlock::HasMoney));
        assert_eq!(delete_block(&facts("0", 2, 1, 0)), Some(DeleteBlock::HasMoney));
    }

    #[test]
    fn goods_on_their_way_or_a_running_shipment_block_a_delete() {
        assert_eq!(delete_block(&facts("0", 0, 2, 0)), Some(DeleteBlock::HasShipped));
        assert_eq!(delete_block(&facts("0", 0, 3, 0)), Some(DeleteBlock::HasShipped));
        assert_eq!(delete_block(&facts("0", 0, 1, 1)), Some(DeleteBlock::ActiveShipment));
        let open = DeleteFacts {
            open_requests: 1,
            ..facts("0", 0, 1, 0)
        };
        assert_eq!(delete_block(&open), Some(DeleteBlock::OpenPaymentRequest));
        let paying = DeleteFacts {
            payer_at_gateway: true,
            ..facts("0", 0, 1, 0)
        };
        assert_eq!(delete_block(&paying), Some(DeleteBlock::PayerAtGateway));
    }

    #[test]
    fn an_order_without_money_or_goods_out_may_be_deleted() {
        assert_eq!(delete_block(&facts("0", 0, 1, 0)), None);
        assert_eq!(delete_block(&facts("0.00", 0, 4, 0)), None);
    }

    #[test]
    fn finalized_orders_refuse_content_changes() {
        assert_eq!(ensure_editable(5), Err(OrderRule::Locked));
        assert_eq!(ensure_editable(2), Ok(()));
    }

    #[test]
    fn every_block_has_its_own_message() {
        let keys = [
            DeleteBlock::HasMoney,
            DeleteBlock::HasShipped,
            DeleteBlock::ActiveShipment,
            DeleteBlock::OpenPaymentRequest,
            DeleteBlock::PayerAtGateway,
        ]
        .map(DeleteBlock::key);
        assert_eq!(keys.len(), keys.iter().collect::<std::collections::HashSet<_>>().len());
    }
}
