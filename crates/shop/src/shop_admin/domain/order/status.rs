//! Order, payment and shipping status ids (S-Cart PHP `ShopOrderStatus`, `ShopPaymentStatus`, `ShopShippingStatus`):
//! logic uses these constants, screens read the labels from the status tables (an administrator may rename them).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-SADM-order-finalized-lock
// @aidlc-story US-SADM-order-cancel-restock
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards

/// New order.
pub const NEW: i32 = 1;
/// Being processed.
pub const PROCESSING: i32 = 2;
/// On hold.
pub const HOLD: i32 = 3;
/// Canceled — goods are back in stock.
pub const CANCELED: i32 = 4;
/// Done.
pub const DONE: i32 = 5;
/// Failed.
pub const FAILED: i32 = 6;
/// Refunded.
pub const REFUNDED: i32 = 7;

/// Order statuses the shop relies on (seeded, never deleted); an administrator may add ids from 8.
pub const BUSINESS_ORDER_STATUSES: [i32; 7] = [NEW, PROCESSING, HOLD, CANCELED, DONE, FAILED, REFUNDED];
/// Finalized statuses: the order content is locked (US-SADM-order-finalized-lock AC1).
pub const LOCKED_STATUSES: [i32; 3] = [CANCELED, DONE, REFUNDED];

/// Payment status ids (`shop_payment_status`), derived from money only.
pub mod payment {
    /// Nothing received.
    pub const UNPAID: i32 = 1;
    /// Part received.
    pub const PARTIAL: i32 = 2;
    /// Fully paid.
    pub const PAID: i32 = 3;
    /// More received than the total (money to give back).
    pub const REFUND: i32 = 4;
    /// Ids the shop relies on.
    pub const BUSINESS: [i32; 4] = [UNPAID, PARTIAL, PAID, REFUND];

    /// Whether the customer paid what the order costs, or more.
    ///
    /// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
    pub fn is_covered(status: i32) -> bool {
        matches!(status, PAID | REFUND)
    }
}

/// Shipping status ids (`shop_shipping_status`).
pub mod shipping {
    /// Not sent.
    pub const NOT_SENT: i32 = 1;
    /// On its way.
    pub const SENDING: i32 = 2;
    /// Delivered.
    pub const SHIPPING_DONE: i32 = 3;
    /// Came back.
    pub const RETURNED: i32 = 4;
    /// Ids the shop relies on.
    pub const BUSINESS: [i32; 4] = [NOT_SENT, SENDING, SHIPPING_DONE, RETURNED];

    /// The goods left the shop (S-Cart PHP `ShopShippingStatus::goodsHaveLeft`).
    pub fn goods_have_left(status: i32) -> bool {
        matches!(status, SENDING | SHIPPING_DONE)
    }
}

/// Whether an order in `status` is finalized (its header, lines and fee rows cannot change).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-finalized-lock
pub fn is_locked(status: i32) -> bool {
    LOCKED_STATUSES.contains(&status)
}

/// Whether an order in `status` is over without a sale: money that still arrives for it has to go back.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
pub fn is_called_off(status: i32) -> bool {
    matches!(status, CANCELED | FAILED | REFUNDED)
}

/// What a status change does to the stock of the order's lines.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-cancel-restock
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StockMove {
    /// Nothing.
    Keep,
    /// Entering Canceled: the goods go back to stock (once — `stock_returned_at`).
    ReturnToStock,
    /// Leaving Canceled: the goods are taken again (all or nothing).
    TakeBack,
}

/// The stock movement of a change from `old` to `new` (no movement when nothing changes).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-cancel-restock
pub fn stock_move(old: i32, new: i32) -> StockMove {
    match (old == CANCELED, new == CANCELED) {
        (false, true) => StockMove::ReturnToStock,
        (true, false) => StockMove::TakeBack,
        _ => StockMove::Keep,
    }
}

/// Settlement hook a status change fires for plugins (S-Cart PHP `gp247_order_success_finish` / `_unfinish`).
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Settlement {
    /// The order became Done.
    Finished,
    /// The order left Done.
    Unfinished,
}

/// The settlement hook of a change from `old` to `new`, if any.
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
pub fn settlement(old: i32, new: i32) -> Option<Settlement> {
    match (old == DONE, new == DONE) {
        (false, true) => Some(Settlement::Finished),
        (true, false) => Some(Settlement::Unfinished),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canceled_done_and_refunded_orders_are_locked() {
        for status in BUSINESS_ORDER_STATUSES {
            assert_eq!(is_locked(status), matches!(status, 4 | 5 | 7), "{status}");
        }
        assert!(!is_locked(8));
    }

    #[test]
    fn entering_and_leaving_canceled_move_stock() {
        assert_eq!(stock_move(NEW, CANCELED), StockMove::ReturnToStock);
        assert_eq!(stock_move(CANCELED, PROCESSING), StockMove::TakeBack);
        assert_eq!(stock_move(CANCELED, CANCELED), StockMove::Keep);
        assert_eq!(stock_move(NEW, DONE), StockMove::Keep);
    }

    #[test]
    fn entering_and_leaving_done_fire_settlement() {
        assert_eq!(settlement(PROCESSING, DONE), Some(Settlement::Finished));
        assert_eq!(settlement(DONE, REFUNDED), Some(Settlement::Unfinished));
        assert_eq!(settlement(NEW, HOLD), None);
    }

    #[test]
    fn goods_have_left_while_sending_or_delivered() {
        assert!(!shipping::goods_have_left(shipping::NOT_SENT));
        assert!(shipping::goods_have_left(shipping::SENDING));
        assert!(shipping::goods_have_left(shipping::SHIPPING_DONE));
        assert!(!shipping::goods_have_left(shipping::RETURNED));
    }
}
