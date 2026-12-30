//! Events of order writes (ADR-shop-admin-order-service-layer decision 6), dispatched inside the write transaction so
//! listeners run only after the commit (S-Cart PHP `ShopEvents` `order.*`).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-adr ADR-shop-admin-order-service-layer

use laravel::event::Event;

/// Kind of the notices about orders (the PHP edition's `type`).
pub const ORDER_NOTICE: &str = "Order";

/// An order was created.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, Event)]
pub struct OrderCreated {
    /// Order id.
    pub id: String,
    /// Placed by a shopper on the storefront, not made by an administrator.
    pub from_storefront: bool,
}

/// The order or shipping status of an order changed.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, Event)]
pub struct OrderStatusChanged {
    /// Order id.
    pub id: String,
    /// `status` or `shipping_status`.
    pub field: &'static str,
    /// Value before.
    pub from: i32,
    /// Value after.
    pub to: i32,
}

/// The payment status of an order changed.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
#[derive(Debug, Clone, Event)]
pub struct OrderPaymentStatusChanged {
    /// Order id.
    pub id: String,
    /// Payment status before.
    pub from: i32,
    /// Payment status after.
    pub to: i32,
}

/// An order was deleted.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-delete-money-guard
#[derive(Debug, Clone, Event)]
pub struct OrderDeleted {
    /// Order id.
    pub id: String,
}
