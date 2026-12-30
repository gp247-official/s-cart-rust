//! The cash gateway: settled outside the site, so it opens no session and refunds nothing (S-Cart PHP `CashPayment`
//! `AppConfig::getInfo`).
// @aidlc-unit storefront
// @aidlc-story US-cash-payment-per-store-config
// @aidlc-story US-LW-checkout-payment-note
// @aidlc-adr ADR-storefront-checkout-payment-methods

use gp247_shop::payment::{CheckoutInfo, PaymentFuture, PaymentGateway};

use crate::CONFIG_KEY;
use crate::config::note;

/// Cash on delivery.
///
/// AI-DLC: unit storefront · story US-cash-payment-per-store-config
#[derive(Debug, Clone, Copy, Default)]
pub struct CashPayment;

impl PaymentGateway for CashPayment {
    fn key(&self) -> &str {
        CONFIG_KEY
    }

    fn label_key(&self) -> &str {
        "admin.cash_payment.title"
    }

    fn settles_offline(&self) -> bool {
        true
    }

    fn checkout_info<'a>(&'a self, store: &'a str) -> PaymentFuture<'a, CheckoutInfo> {
        Box::pin(async move {
            // WHY: the note only helps; without it the shopper can still order.
            let note = note(store).await.unwrap_or_else(|error| {
                tracing::warn!(%error, "the note of CashPayment could not be read");
                String::new()
            });
            CheckoutInfo {
                note,
                image_url: String::new(),
            }
        })
    }
}
