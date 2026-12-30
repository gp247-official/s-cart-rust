//! Everything one request needs to resolve and check addresses for a store: running providers, the store's
//! configuration (store rows over GLOBAL), translations and a memo of provider schemas. Built per request and
//! never shared between requests (S-Cart PHP bound these classes `scoped()`).
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-unified-field-rules
// @aidlc-adr ADR-shop-address-capability-provider-contract

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use gp247_core::compat_foundation::application::config_repository::ConfigValues;
use gp247_core::compat_foundation::application::translation::Catalog;
use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::kernel::locale::Locale;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::{ActiveExtensions, ActiveSnapshot};

use super::providers::{AddressProviderEntry, AddressProviders, served_countries};
use crate::shop_address::contract::AddressSchema;

/// Limits of provider calls, from the shop configuration.
///
/// AI-DLC: unit shop-address · story US-shop-address-free-text-fallback
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallLimits {
    /// Time limit of one provider call, in milliseconds.
    pub timeout_ms: u64,
    /// Lifetime of cached option lists, in seconds.
    pub cache_ttl_secs: u64,
}

impl Default for CallLimits {
    fn default() -> Self {
        Self {
            timeout_ms: 3000,
            cache_ttl_secs: 86_400,
        }
    }
}

/// Address facts of one store for one request.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
pub struct AddressContext {
    store: StoreId,
    locale: Locale,
    providers: Arc<AddressProviders>,
    running: Vec<AddressProviderEntry>,
    store_values: ConfigValues,
    global_values: ConfigValues,
    catalog: Arc<Catalog>,
    limits: CallLimits,
    schemas: Mutex<BTreeMap<(String, String), Option<AddressSchema>>>,
}

impl AddressContext {
    /// Loads the context of `store` in `locale` with the running extensions of the process.
    ///
    /// # Errors
    ///
    /// Container, configuration or extension state failures.
    ///
    /// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
    pub async fn load(store: &StoreId, locale: Locale) -> laravel::Result<Self> {
        let active = laravel::resolve::<ActiveExtensions>().await?;
        let snapshot = active.current().await;
        Self::load_with(store, locale, snapshot).await
    }

    /// Same as [`Self::load`] with a given extension snapshot (tests and previews of another state).
    ///
    /// # Errors
    ///
    /// Container or configuration failures.
    ///
    /// AI-DLC: unit shop-address · story US-shop-address-provider-contract
    pub async fn load_with(store: &StoreId, locale: Locale, snapshot: Arc<ActiveSnapshot>) -> laravel::Result<Self> {
        let providers: Arc<AddressProviders> = laravel::resolve::<AddressProviders>().await?.into();
        let repository = laravel::resolve::<CoreConfigRepository>().await?;
        let store_values = repository.values(store).await?;
        let global_values = if store.is_global() {
            Arc::clone(&store_values)
        } else {
            repository.values(&StoreId::global()).await?
        };
        let catalog = laravel::resolve::<CoreTranslations>().await?.snapshot();
        let shop = laravel::config().section::<crate::ShopConfig>().clone();
        let limits = CallLimits {
            timeout_ms: shop.address_provider_timeout_ms,
            cache_ttl_secs: shop.address_cache_ttl_secs,
        };
        let running = providers.running(store, &snapshot);
        Ok(Self {
            store: store.clone(),
            locale,
            providers,
            running,
            store_values,
            global_values,
            catalog,
            limits,
            schemas: Mutex::new(BTreeMap::new()),
        })
    }

    /// Store.
    pub fn store(&self) -> &StoreId {
        &self.store
    }

    /// Locale.
    pub fn locale(&self) -> &Locale {
        &self.locale
    }

    /// Provider registry and log throttle.
    pub fn providers(&self) -> &AddressProviders {
        &self.providers
    }

    /// Providers running for the store.
    pub fn running(&self) -> &[AddressProviderEntry] {
        &self.running
    }

    /// Countries served for the store.
    pub fn served(&self) -> Vec<String> {
        served_countries(&self.running)
    }

    /// Provider call limits.
    pub fn limits(&self) -> CallLimits {
        self.limits
    }

    /// Configuration value of `key`: the store row, else the GLOBAL row.
    pub fn config(&self, key: &str) -> Option<String> {
        self.store_values
            .get(key)
            .or_else(|| self.global_values.get(key))
            .cloned()
    }

    /// Text of `key` in the context's locale (English fallback), or `None` when untranslated.
    pub fn text(&self, key: &str) -> Option<String> {
        self.catalog
            .text(self.locale.as_str(), key)
            .or_else(|| self.catalog.text(Locale::FALLBACK, key))
            .map(str::to_string)
    }

    /// Text of `key` with `params`, the key itself when untranslated.
    pub fn trans(&self, key: &str, params: &[(&str, &str)]) -> String {
        self.catalog.translate(&self.locale, key, None, params)
    }

    /// Memoised schema of `(provider, country)`; `load` runs once per pair and request.
    pub(crate) fn memo_schema(&self, key: (String, String)) -> Option<Option<AddressSchema>> {
        self.schemas.lock().ok().and_then(|m| m.get(&key).cloned())
    }

    /// Remembers a schema (or its absence) for the rest of the request.
    pub(crate) fn remember_schema(&self, key: (String, String), schema: Option<AddressSchema>) {
        if let Ok(mut memo) = self.schemas.lock() {
            memo.insert(key, schema);
        }
    }
}
