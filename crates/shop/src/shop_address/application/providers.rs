//! Address providers of the application: the capability registry locked at boot, which providers run for a
//! store, which one serves a country, and a throttle so a failing provider does not flood the log.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-provider-contract
// @aidlc-story US-shop-address-free-text-fallback
// @aidlc-adr ADR-shop-address-capability-provider-contract

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::ActiveSnapshot;
use gp247_core::plugin_manager::application::capabilities::{CapabilityRegistry, RegisteredProvider};

use crate::shop_address::contract::AddressCapability;

/// A registered address provider.
pub type AddressProviderEntry = RegisteredProvider<AddressCapability>;

/// Longest provider error text written to the log.
const ERROR_MAX: usize = 200;

/// How often the same provider failure is logged.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// The address providers declared by every crate, held in the container.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
pub struct AddressProviders {
    registry: CapabilityRegistry<AddressCapability>,
    logged: Mutex<HashMap<(String, &'static str), Instant>>,
}

impl AddressProviders {
    /// Wraps the locked registry.
    pub fn new(registry: CapabilityRegistry<AddressCapability>) -> Self {
        Self {
            registry,
            logged: Mutex::new(HashMap::new()),
        }
    }

    /// Every declared provider.
    pub fn all(&self) -> &[AddressProviderEntry] {
        self.registry.all()
    }

    /// Providers whose extension runs for `store`.
    pub fn running(&self, store: &StoreId, snapshot: &ActiveSnapshot) -> Vec<AddressProviderEntry> {
        self.registry.providers_for(store, snapshot)
    }

    /// Logs a failure of `provider` in `method`, at most once a minute per pair.
    pub fn report(&self, provider: &str, method: &'static str, error: &str) {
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
            // WHY: the text comes from the provider; keep it short and printable so it cannot flood or forge lines.
            let error: String = error.chars().filter(|c| !c.is_control()).take(ERROR_MAX).collect();
            tracing::warn!(
                capability = "address",
                provider,
                method,
                error = %error,
                "address provider failed; the form falls back to free text"
            );
        }
    }
}

/// Countries the providers in `running` serve, sorted.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
pub fn served_countries(running: &[AddressProviderEntry]) -> Vec<String> {
    running
        .iter()
        .flat_map(|p| p.provider.countries().iter().map(|c| c.to_uppercase()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The provider serving `country`: `preferred` when it serves it, else the smallest id (S-Cart PHP
/// `keyForCountry`).
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
pub fn pick<'a>(
    running: &'a [AddressProviderEntry],
    country: &str,
    preferred: Option<&str>,
) -> Option<&'a AddressProviderEntry> {
    let mut serving: Vec<&AddressProviderEntry> = running
        .iter()
        .filter(|p| p.provider.countries().iter().any(|c| c.eq_ignore_ascii_case(country)))
        .collect();
    serving.sort_by(|a, b| a.id.cmp(&b.id));
    preferred
        .and_then(|id| serving.iter().find(|p| p.id == id).copied())
        .or_else(|| serving.first().copied())
}
