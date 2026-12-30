//! Closes the payment request of a storefront order once the order no longer wants its money: it was finalized, or paid
//! another way (ADR-storefront-checkout-payment-methods decision 9). Runs after the order's transaction committed.
// @aidlc-unit storefront
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-adr ADR-storefront-checkout-payment-methods

use laravel::event::{Event, listener};

use crate::shop_admin::application::order::events::{OrderPaymentStatusChanged, OrderStatusChanged};
use crate::shop_admin::application::order::purposes::close_stale_checkouts;

/// Closes what order `id` no longer needs; a failure is reported, not returned: the change of the order is saved, and
/// its purpose refuses the payment anyway.
async fn close(id: &str) {
    if let Err(error) = close_stale_checkouts(id).await {
        laravel::report(error);
    }
}

/// After a status change.
///
/// # Errors
///
/// None: failures are reported.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
#[listener]
pub async fn close_checkout_after_status(event: Event<OrderStatusChanged>) -> laravel::Result<()> {
    if event.field == "status" {
        close(&event.id).await;
    }
    Ok(())
}

/// After money changed the payment status.
///
/// # Errors
///
/// None: failures are reported.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
#[listener]
pub async fn close_checkout_after_payment(event: Event<OrderPaymentStatusChanged>) -> laravel::Result<()> {
    close(&event.id).await;
    Ok(())
}
