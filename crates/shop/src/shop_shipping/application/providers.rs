//! Shipping providers of the application: the capability registry locked at boot, which carriers run for a store,
//! what each can do (P4 from its accessors, P2 from the `features` its manifest declares), and a throttle so a failing
//! carrier does not flood the log.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::ActiveSnapshot;
use gp247_core::plugin_manager::application::capabilities::{Capability, CapabilityRegistry, RegisteredProvider};
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use serde::Serialize;

use crate::shop_shipping::contract::{ProviderError, ShippingCapability};
use crate::shop_shipping::domain::tracking::log_text;

/// A registered shipping provider.
pub type ShippingProviderEntry = RegisteredProvider<ShippingCapability>;

/// Prefix of the ids the core gives external services (P2).
pub const SERVICE_PREFIX: &str = "svc:";

/// How often the same provider failure is logged.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// The shipping providers declared by every crate, held in the container.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub struct ShippingProviders {
    registry: CapabilityRegistry<ShippingCapability>,
    logged: Mutex<HashMap<(String, &'static str), Instant>>,
}

impl ShippingProviders {
    /// Wraps the locked registry.
    pub fn new(registry: CapabilityRegistry<ShippingCapability>) -> Self {
        Self {
            registry,
            logged: Mutex::new(HashMap::new()),
        }
    }

    /// The registry.
    pub fn registry(&self) -> &CapabilityRegistry<ShippingCapability> {
        &self.registry
    }

    /// Carriers running for `store`, in order (P4 then P2).
    pub fn running(&self, store: &StoreId, snapshot: &ActiveSnapshot) -> Vec<ShippingProviderEntry> {
        self.registry.providers_for(store, snapshot)
    }

    /// The carrier `id` when it runs for `store`.
    pub fn find(&self, store: &StoreId, snapshot: &ActiveSnapshot, id: &str) -> Option<ShippingProviderEntry> {
        self.running(store, snapshot).into_iter().find(|p| p.id == id)
    }

    /// Logs a failure of `provider` in `method`, at most once a minute per pair.
    pub fn report(&self, provider: &str, method: &'static str, error: &ProviderError) {
        let now = Instant::now();
        let due = match self.logged.lock() {
            Ok(mut logged) => {
                let key = (provider.to_string(), method);
                let due = logged.get(&key).is_none_or(|at| now.duration_since(*at) >= LOG_EVERY);
                if due {
                    logged.insert(key, now);
                }
                due
            }
            // WHY: a poisoned throttle must not silence failures.
            Err(_) => true,
        };
        if due {
            let (code, reason) = (log_text(&error.code), log_text(&error.message));
            tracing::warn!(
                capability = "shipping",
                provider,
                method,
                code = code.as_str(),
                reason = reason.as_str(),
                "shipping provider failed"
            );
        }
    }
}

/// What a carrier can do beyond quoting.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct CapabilitySet {
    /// Books shipments.
    pub shipments: bool,
    /// Cancels shipments.
    pub cancel: bool,
    /// Provides labels and invoices.
    pub documents: bool,
    /// Reports tracking on request.
    pub tracking: bool,
    /// Receives webhooks.
    pub webhook: bool,
    /// Collects cash on delivery.
    pub cod: bool,
}

/// Capabilities of `entry`: from the accessors of a bundled provider, from the declared `features` of an external
/// service (its adapter cannot know them; ADR-shop-shipping-capability-provider-contract §5).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-external-adapter
pub fn capabilities(entry: &ShippingProviderEntry, snapshot: &ActiveSnapshot) -> CapabilitySet {
    if let Some(key) = entry.id.strip_prefix(SERVICE_PREFIX) {
        let features: Vec<String> = snapshot
            .get(ExtensionGroup::Plugins, key)
            .and_then(|e| {
                e.manifest
                    .capabilities
                    .iter()
                    .find(|c| c.name == ShippingCapability::NAME)
            })
            .map(|c| c.features.clone())
            .unwrap_or_default();
        let has = |name: &str| features.iter().any(|f| f == name);
        return CapabilitySet {
            shipments: has("shipments"),
            cancel: has("cancel"),
            documents: has("documents"),
            tracking: has("tracking"),
            webhook: has("webhook"),
            cod: has("cod"),
        };
    }
    let provider = &entry.provider;
    CapabilitySet {
        shipments: provider.shipments().is_some(),
        cancel: provider.cancellation().is_some(),
        documents: provider.documents().is_some(),
        tracking: provider.tracking().is_some(),
        webhook: provider.webhooks().is_some(),
        cod: provider.supports_cod(),
    }
}
