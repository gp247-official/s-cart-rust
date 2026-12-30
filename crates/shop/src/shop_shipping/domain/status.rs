//! Normalised shipment status and how it maps onto the order's `shipping_status` (S-Cart PHP `ShipmentStatus`).
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-shipment-lifecycle
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

use serde::{Deserialize, Serialize};

/// Order `shipping_status`: not sent.
pub const ORDER_NOT_SENT: i32 = 1;
/// Order `shipping_status`: on its way.
pub const ORDER_SENDING: i32 = 2;
/// Order `shipping_status`: delivered.
pub const ORDER_SHIPPING_DONE: i32 = 3;
/// Order `shipping_status`: returned.
pub const ORDER_RETURNED: i32 = 4;

/// Order statuses (`gp247_shop_order.status`) in which shipments can only be viewed: cancelled, done, refunded.
pub const LOCKED_ORDER_STATUSES: [i32; 3] = [4, 5, 7];

/// Status of a shipment, the same ten values for every carrier.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipmentStatus {
    /// Booked, not picked up yet.
    #[default]
    Pending,
    /// Picked up.
    PickedUp,
    /// In transit.
    InTransit,
    /// Out for delivery.
    OutForDelivery,
    /// Delivery attempt failed.
    DeliveryFailed,
    /// Delivered.
    Delivered,
    /// Coming back to the sender.
    Returning,
    /// Back at the sender.
    Returned,
    /// Cancelled.
    Cancelled,
    /// Carrier exception.
    Exception,
}

impl ShipmentStatus {
    /// Every status, in declaration order.
    pub const ALL: [Self; 10] = [
        Self::Pending,
        Self::PickedUp,
        Self::InTransit,
        Self::OutForDelivery,
        Self::DeliveryFailed,
        Self::Delivered,
        Self::Returning,
        Self::Returned,
        Self::Cancelled,
        Self::Exception,
    ];

    /// The stored text (`picked_up`…).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::PickedUp => "picked_up",
            Self::InTransit => "in_transit",
            Self::OutForDelivery => "out_for_delivery",
            Self::DeliveryFailed => "delivery_failed",
            Self::Delivered => "delivered",
            Self::Returning => "returning",
            Self::Returned => "returned",
            Self::Cancelled => "cancelled",
            Self::Exception => "exception",
        }
    }

    /// Parses a stored text, `None` when unknown.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == text)
    }

    /// A stored text; unknown values read as pending (S-Cart PHP `tryFrom(...) ?? PENDING`).
    pub fn from_stored(text: &str) -> Self {
        Self::parse(text).unwrap_or_default()
    }

    /// The order `shipping_status` this status means.
    ///
    /// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
    pub fn order_shipping_status(self) -> i32 {
        match self {
            Self::Pending | Self::Cancelled => ORDER_NOT_SENT,
            Self::Delivered => ORDER_SHIPPING_DONE,
            Self::Returned => ORDER_RETURNED,
            _ => ORDER_SENDING,
        }
    }

    /// Whether nothing changes after this status.
    pub fn is_final(self) -> bool {
        matches!(self, Self::Delivered | Self::Returned | Self::Cancelled)
    }

    /// Translation key of the label.
    pub fn label_key(self) -> String {
        format!("admin.shipment.status_{}", self.as_str())
    }
}

/// Whether an order in `order_status` only shows its shipments.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub fn order_locked(order_status: i32) -> bool {
    LOCKED_ORDER_STATUSES.contains(&order_status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_round_trips_through_its_text() {
        for status in ShipmentStatus::ALL {
            assert_eq!(ShipmentStatus::parse(status.as_str()), Some(status));
            let json = serde_json::to_string(&status).unwrap();
            assert_eq!(json, format!("\"{}\"", status.as_str()));
        }
        assert_eq!(ShipmentStatus::from_stored("lost"), ShipmentStatus::Pending);
    }

    #[test]
    fn locked_orders_are_cancelled_done_or_refunded() {
        assert!(order_locked(4) && order_locked(5) && order_locked(7));
        assert!(!order_locked(1) && !order_locked(2));
    }
}
