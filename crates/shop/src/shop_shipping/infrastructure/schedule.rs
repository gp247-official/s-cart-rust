//! Periodic tracking sync (VPS edition — S-Cart PHP refreshed lazily when an order was opened): every five minutes,
//! on one runner and never two runs at once, the shipments due for a sync ask their carrier
//! (ADR-shop-shipping-shipment-tracking-channels §4).
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-tracking-webhook
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use laravel::container::Registrar;
use laravel::prelude::*;

use crate::shop_shipping::application::events::sync_due;

/// Name of the scheduled task.
pub const TASK: &str = "gp247-shipping-tracking-sync";

/// Registers the sync task.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub fn register(app: &mut Registrar) {
    app.schedule()
        .call(|| async {
            if let Err(error) = sync_due(current_locale().as_str()).await {
                tracing::warn!(%error, "scheduled shipping sync failed");
            }
        })
        .name(TASK)
        .every_five_minutes()
        .on_one_runner()
        // WHY: a full batch of slow carriers outlasts the five minutes; the lock of a crashed run ends by itself.
        .without_overlapping_for(30.minutes());
}
