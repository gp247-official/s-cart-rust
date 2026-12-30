//! Carrier webhooks of bundled carriers (ADR-shop-shipping-shipment-tracking-channels §2): one route
//! `POST /{GP247_SHIPPING_WEBHOOK_PREFIX}/{key}` outside the storefront group (no session, no CSRF — the carrier
//! authenticates), body at most 1 MB, rate limited. The carrier's provider checks the call and turns it into events;
//! the shop stores them once and moves shipments and orders. Unknown tracking numbers still answer `200` so carriers
//! stop retrying.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-tracking-webhook
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::plugin_manager::application::active::ActiveExtensions;
use gp247_core::plugin_manager::application::capabilities::ProviderOwner;
use laravel::http::StatusCode;
use laravel::prelude::*;

use crate::shop_shipping::application::events::{EventScope, SOURCE_WEBHOOK, apply_events_scoped};
use crate::shop_shipping::application::guard::guarded;
use crate::shop_shipping::application::providers::ShippingProviders;
use crate::shop_shipping::application::shipments::by_tracking;
use crate::shop_shipping::contract::{ProviderError, ShipmentLookup, WebhookRequest};

/// Longest carrier key in the URL.
const KEY_MAX: usize = 100;

/// Whether `key` may name a carrier in the URL (`[A-Za-z0-9_]{1,100}`).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= KEY_MAX && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Store of a shipment of one carrier, by tracking number.
struct TrackingLookup {
    plugin_key: String,
}

impl ShipmentLookup for TrackingLookup {
    fn store_of<'a>(&'a self, tracking_number: &'a str) -> Pin<Box<dyn Future<Output = Option<String>> + Send + 'a>> {
        Box::pin(async move {
            by_tracking(&self.plugin_key, tracking_number)
                .await
                .ok()
                .flatten()
                .map(|s| s.store_id)
        })
    }
}

/// The call as the provider sees it.
fn webhook_request(request: &Request) -> WebhookRequest {
    let headers = request
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|v| (name.as_str().to_ascii_lowercase(), v.to_string()))
        })
        .collect();
    let full = request.full_url();
    WebhookRequest {
        method: request.method().as_str().to_string(),
        headers,
        query: full.split_once('?').map(|(_, q)| q.to_string()).unwrap_or_default(),
        body: request.content().map(|b| b.to_vec()).unwrap_or_default(),
    }
}

/// An empty answer with `code`.
fn status(code: u16) -> Response {
    let code = StatusCode::from_u16(code).unwrap_or(StatusCode::OK);
    (code, "").into_response()
}

/// Receives a carrier webhook.
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub async fn receive(Params(key): Params<String>, request: Request) -> laravel::Result<Response> {
    if !valid_key(&key) {
        return Ok(status(404));
    }
    let providers = laravel::resolve::<ShippingProviders>().await?;
    let snapshot = laravel::resolve::<ActiveExtensions>().await?.current().await;
    let Some(entry) = providers.registry().all().iter().find(|p| p.id == key).cloned() else {
        return Ok(status(404));
    };
    let running = match &entry.owner {
        ProviderOwner::Core => true,
        ProviderOwner::Extension { group, key } => snapshot.get(*group, key).is_some_and(|e| e.enabled_globally),
    };
    if !running || entry.provider.webhooks().is_none() {
        return Ok(status(404));
    }
    let call = webhook_request(&request);
    let provider = Arc::clone(&entry.provider);
    let lookup = TrackingLookup {
        plugin_key: key.clone(),
    };
    let limit = laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_provider_timeout_ms;
    let handled = guarded(limit, async move {
        match provider.webhooks() {
            Some(hooks) => hooks.handle(&call, &lookup).await,
            None => Err(ProviderError::new("not_supported", "")),
        }
    })
    .await;
    let result = match handled {
        Ok(result) => result,
        Err(error) => {
            providers.report(&key, "webhook", &error);
            return Ok(status(500));
        }
    };
    if !result.verified {
        return Ok(status(if result.http_status >= 400 {
            result.http_status
        } else {
            403
        }));
    }
    let scope = EventScope {
        store: result.store.clone(),
        require_running: true,
    };
    if let Err(error) =
        apply_events_scoped(&key, result.events, SOURCE_WEBHOOK, current_locale().as_str(), &scope).await
    {
        tracing::error!(provider = %key, %error, "carrier webhook could not be applied");
        return Ok(status(500));
    }
    let code = StatusCode::from_u16(result.http_status).unwrap_or(StatusCode::OK);
    Ok((code, "OK").into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carrier_keys_in_the_url_are_letters_digits_and_underscores() {
        assert!(valid_key("ShippingGHTK") && valid_key("ship_1"));
        assert!(!valid_key("") && !valid_key("svc:Cloud") && !valid_key("a-b") && !valid_key(&"k".repeat(101)));
    }
}
