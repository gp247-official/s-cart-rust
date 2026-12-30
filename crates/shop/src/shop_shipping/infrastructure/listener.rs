//! Tracking events pushed by external shipping services (P2): the core checks the `v1` signature, the nonce and
//! the approved capability, then fires `ServiceWebhookReceived` from its queue; this listener takes `shipping`
//! `tracking` messages and applies their events to the service's own shipments only (ADR-shop-shipping-shipment-
//! tracking-channels §3). Re-sent messages change nothing: events are stored once by their dedupe key.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-story US-shop-shipping-tracking-webhook
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::plugin_manager::application::capabilities::Capability;
use gp247_core::plugin_manager::application::events::ServiceWebhookReceived;
use laravel::event::{Event, listener};
use serde::Deserialize;

use crate::shop_shipping::application::events::{EventScope, SOURCE_WEBHOOK, apply_events_scoped};
use crate::shop_shipping::application::providers::SERVICE_PREFIX;
use crate::shop_shipping::contract::{ShippingCapability, TrackingEvent};
use gp247_core::plugin_manager::application::active::ActiveExtensions;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;

/// Event name of tracking messages (`shipping_v1`).
pub const TRACKING_EVENT: &str = "tracking";

/// `data` of a tracking message.
#[derive(Debug, Deserialize)]
struct TrackingData {
    events: Vec<TrackingEvent>,
}

/// Applies the tracking events of an external shipping service.
///
/// # Errors
///
/// Database failures (the queue retries; applied events are not applied twice).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-external-adapter
#[listener]
pub async fn apply_service_tracking(message: Event<ServiceWebhookReceived>) -> laravel::Result<()> {
    if message.capability != ShippingCapability::NAME || message.event != TRACKING_EVENT {
        return Ok(());
    }
    let Ok(data) = serde_json::from_str::<TrackingData>(&message.payload) else {
        tracing::warn!(service = %message.key, "shipping tracking message with an invalid body ignored");
        return Ok(());
    };
    let snapshot = laravel::resolve::<ActiveExtensions>().await?.current().await;
    let declares_webhook = snapshot
        .get(ExtensionGroup::Plugins, &message.key)
        .is_some_and(|service| {
            service
                .manifest
                .capabilities
                .iter()
                .any(|c| c.name == ShippingCapability::NAME && c.features.iter().any(|f| f == "webhook"))
        });
    if !declares_webhook {
        tracing::warn!(service = %message.key, "shipping tracking message from a service that does not declare webhooks ignored");
        return Ok(());
    }
    let plugin_key = format!("{SERVICE_PREFIX}{}", message.key);
    let scope = EventScope {
        store: None,
        require_running: true,
    };
    apply_events_scoped(
        &plugin_key,
        data.events,
        SOURCE_WEBHOOK,
        current_locale().as_str(),
        &scope,
    )
    .await?;
    Ok(())
}
