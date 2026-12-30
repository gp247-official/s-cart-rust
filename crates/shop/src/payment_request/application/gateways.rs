//! The payment gateways running for a store (S-Cart PHP `GatewayRegistry`, `ManualGateway`, `collectGateways`): the
//! core `manual` gateway, bundled plugins, and external services through the `payment` adapter, keyed by the gateway
//! key stored on requests.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-gateway-capability
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-payment-request-gateway-capability
// @aidlc-adr ADR-payment-request-service-gateway

use std::sync::Arc;
use std::time::Duration;

use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::application::active::ActiveSnapshot;
use gp247_core::plugin_manager::application::capabilities::{Capability, CapabilityRegistry};

use super::guard::guarded;
use crate::payment_request::contract::{CheckoutFacts, PaymentCapability, PaymentGateway};
use crate::payment_request::domain::model::{MANUAL_GATEWAY, PaymentRequest};

/// Prefix of registry ids of external services.
const SERVICE_ID_PREFIX: &str = "svc:";
/// Time limit of an availability check.
const AVAILABLE_TIMEOUT: Duration = Duration::from_secs(3);

/// Money recorded by hand (bank transfer, cash): always there, never opens a session.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
#[derive(Debug, Clone, Copy, Default)]
pub struct ManualGateway;

impl PaymentGateway for ManualGateway {
    fn key(&self) -> &str {
        MANUAL_GATEWAY
    }

    fn label_key(&self) -> &str {
        "admin.payment_request.gateway_manual"
    }
}

/// A gateway running for a store.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
#[derive(Clone)]
pub struct GatewayEntry {
    /// Gateway key.
    pub key: String,
    /// Translation key of its name; the name itself for an external service.
    pub label_key: String,
    /// The gateway.
    pub gateway: Arc<dyn PaymentGateway>,
    /// Whether it opens payment sessions.
    pub collects: bool,
    /// Whether it refunds its collections.
    pub refunds: bool,
}

/// A way to pay offered at checkout.
///
/// AI-DLC: unit payment-request · story US-LW-checkout-payment-note
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutMethod {
    /// Gateway key.
    pub key: String,
    /// Translation key of its name; the name itself for an external service.
    pub label_key: String,
    /// The order is complete once placed: no gateway is called.
    pub offline: bool,
    /// Instructions, plain text.
    pub note: String,
    /// Image (blank when none).
    pub image_url: String,
}

/// The gateways of the application, locked at boot.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
pub struct Gateways {
    registry: CapabilityRegistry<PaymentCapability>,
}

/// Whether `entry` can pay a checkout: it collects online or settles outside the site, and is not money recorded by hand.
fn serves_checkout(entry: &GatewayEntry) -> bool {
    let online = entry.collects && entry.gateway.collector().is_some();
    entry.key != MANUAL_GATEWAY && (online || entry.gateway.settles_offline())
}

impl Gateways {
    /// The gateways of `registry`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
    pub fn new(registry: CapabilityRegistry<PaymentCapability>) -> Self {
        Self { registry }
    }

    /// Gateways running for `store`, in registry order, one per key (the first wins).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
    pub fn running(&self, store: &StoreId, snapshot: &ActiveSnapshot) -> Vec<GatewayEntry> {
        let versions = [PaymentCapability::VERSION, PaymentCapability::VERSION.saturating_sub(1)];
        let services = snapshot.services_providing(store, PaymentCapability::NAME, &versions);
        let mut entries: Vec<GatewayEntry> = Vec::new();
        for registered in self.registry.providers_for(store, snapshot) {
            let gateway = registered.provider;
            let key = gateway.key().to_string();
            if key.is_empty() || key.chars().count() > 32 || entries.iter().any(|e| e.key == key) {
                tracing::warn!(gateway = %key.chars().take(64).collect::<String>(), "payment gateway skipped: empty, too long or duplicate key");
                continue;
            }
            let service = services
                .iter()
                .find(|s| registered.id.starts_with(SERVICE_ID_PREFIX) && s.key == key);
            // WHY the manifest: the adapter only knows the key of its service.
            let label_key = service.map_or_else(|| gateway.label_key().to_string(), |s| s.manifest.name.clone());
            let (collects, refunds) = if registered.id.starts_with(SERVICE_ID_PREFIX) {
                // WHY: the service adapter implements both; the manifest says what the service really does.
                let features: Vec<String> = service
                    .into_iter()
                    .flat_map(|s| s.manifest.capabilities.iter())
                    .filter(|c| c.name == PaymentCapability::NAME)
                    .flat_map(|c| c.features.iter().cloned())
                    .collect();
                (
                    features.is_empty() || features.iter().any(|f| f == "collect"),
                    features.iter().any(|f| f == "refund"),
                )
            } else {
                (gateway.collector().is_some(), gateway.refunder().is_some())
            };
            entries.push(GatewayEntry {
                label_key,
                key,
                gateway,
                collects,
                refunds,
            });
        }
        entries
    }

    /// Gateway `key` when it runs for `store`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
    pub fn find(&self, key: &str, store: &StoreId, snapshot: &ActiveSnapshot) -> Option<GatewayEntry> {
        self.running(store, snapshot).into_iter().find(|e| e.key == key)
    }

    /// Whether a checkout of `store` could be paid at all, whatever it is for: a gateway that collects online or settles
    /// outside the site runs.
    ///
    /// AI-DLC: unit payment-request · story US-LW-checkout-payment-note
    pub fn has_checkout_method(&self, store: &StoreId, snapshot: &ActiveSnapshot) -> bool {
        self.running(store, snapshot).iter().any(serves_checkout)
    }

    /// Whether gateway `key` runs for `store` and can be asked to collect money online.
    ///
    /// AI-DLC: unit payment-request · story US-LW-web-order-unpaid-gateway
    pub fn collects(&self, key: &str, store: &StoreId, snapshot: &ActiveSnapshot) -> bool {
        self.running(store, snapshot)
            .iter()
            .any(|entry| entry.key == key && entry.collects && entry.gateway.collector().is_some())
    }

    /// Ways to pay a checkout of `facts` may offer: gateways of the store that collect online or settle outside the
    /// site, except money recorded by hand. One that fails or is slow to answer is left out.
    ///
    /// AI-DLC: unit payment-request · story US-LW-checkout-payment-note
    pub async fn checkout_methods(&self, facts: &CheckoutFacts, snapshot: &ActiveSnapshot) -> Vec<CheckoutMethod> {
        let store = StoreId::parse(&facts.store_id).unwrap_or_else(|_| StoreId::root());
        let mut methods = Vec::new();
        for entry in self.running(&store, snapshot) {
            if !serves_checkout(&entry) {
                continue;
            }
            let offline = entry.gateway.settles_offline();
            let asked = guarded(laravel::task::timeout(AVAILABLE_TIMEOUT, async {
                if !entry.gateway.offered_at_checkout(facts).await {
                    return None;
                }
                Some(entry.gateway.checkout_info(&facts.store_id).await)
            }))
            .await;
            match asked {
                Ok(Ok(Some(info))) => methods.push(CheckoutMethod {
                    key: entry.key,
                    label_key: entry.label_key,
                    offline,
                    note: info.note.trim().to_string(),
                    image_url: info.image_url,
                }),
                Ok(Ok(None)) => {}
                _ => tracing::warn!(gateway = %entry.key, "payment gateway left out of a checkout: it did not answer"),
            }
        }
        methods
    }

    /// Gateways a payer may choose for `request`: they collect, are not `manual` and say the store can use them (a
    /// failing or slow check hides the gateway).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
    pub async fn collect_gateways(&self, request: &PaymentRequest, snapshot: &ActiveSnapshot) -> Vec<GatewayEntry> {
        let store = StoreId::parse(&request.store_id).unwrap_or_else(|_| StoreId::root());
        let mut usable = Vec::new();
        for entry in self.running(&store, snapshot) {
            if !entry.collects || entry.key == MANUAL_GATEWAY || entry.gateway.collector().is_none() {
                continue;
            }
            let check = guarded(laravel::task::timeout(
                AVAILABLE_TIMEOUT,
                entry.gateway.available_for(request),
            ))
            .await;
            match check {
                Ok(Ok(true)) => usable.push(entry),
                Ok(Ok(false)) => {}
                _ => {
                    tracing::warn!(gateway = %entry.key, request = request.id, "payment gateway availability check failed")
                }
            }
        }
        usable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manual_gateway_records_by_hand_only() {
        let manual = ManualGateway;
        assert_eq!(manual.key(), MANUAL_GATEWAY);
        assert!(manual.collector().is_none());
        assert!(manual.refunder().is_none());
        assert!(manual.payouts().is_none());
    }
}
