//! Shipping settings of a store as the services read them (store row, else GLOBAL): on/off, pick-up address with
//! its catalogue codes, default weight, sync interval, COD auto-record and COD payment methods; and the readiness
//! checks, read fresh from the table for the screens that show them.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-origin-config
// @aidlc-story US-shop-shipping-readiness-check
// @aidlc-adr ADR-shop-shipping-settings-tab-and-origin

use std::collections::BTreeMap;
use std::sync::Arc;

use gp247_core::admin_shell::application::translator::translator;
use gp247_core::compat_foundation::application::config_repository::ConfigValues;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::compat_foundation::infrastructure::routes::normalize_prefix;
use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::ActiveExtensions;
use laravel::db;
use serde::Serialize;

use super::providers::ShippingProviders;
use crate::shop_address::domain::resolution::AddressMeta;
use crate::shop_shipping::contract::{AddressCodes, ShippingAddress};
use crate::shop_shipping::domain::readiness::{Check, CheckState, Fix, ProviderFact, checks};
use crate::shop_shipping::domain::settings::{
    self as keys, COD_AUTO_RECORD, DEFAULT_WEIGHT, ORIGIN_META, SYNC_INTERVAL, USE_SHIPPING, is_on,
};

/// Admin path of the shipping tab.
pub const SHIPPING_TAB_PATH: &str = "config/shipping";
/// Admin path of the configuration hub (the customer tab lives there once the shop configuration has it).
pub const HUB_PATH: &str = "config";
/// Admin path of the extensions screen.
pub const PLUGINS_PATH: &str = "extension";

/// Settings of one store (store row, else GLOBAL), from the shared configuration cache.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
#[derive(Debug, Clone)]
pub struct StoreSettings {
    store: StoreId,
    own: ConfigValues,
    global: ConfigValues,
}

impl StoreSettings {
    /// Loads the settings of `store`.
    ///
    /// # Errors
    ///
    /// Container or configuration failures.
    pub async fn load(store: &StoreId) -> laravel::Result<Self> {
        let repository = laravel::resolve::<CoreConfigRepository>().await?;
        let own = repository.values(store).await?;
        let global = if store.is_global() {
            Arc::clone(&own)
        } else {
            repository.values(&StoreId::global()).await?
        };
        Ok(Self {
            store: store.clone(),
            own,
            global,
        })
    }

    /// Store.
    pub fn store(&self) -> &StoreId {
        &self.store
    }

    /// Value of `key` (store row, else GLOBAL).
    pub fn get(&self, key: &str) -> Option<String> {
        self.own
            .get(key)
            .filter(|v| !v.trim().is_empty())
            .or_else(|| self.global.get(key))
            .cloned()
    }

    /// Whether shipping is on.
    pub fn use_shipping(&self) -> bool {
        is_on(self.get(USE_SHIPPING).as_deref())
    }

    /// Default unit weight in grams.
    pub fn default_weight_grams(&self) -> u32 {
        keys::default_weight_grams(self.get(DEFAULT_WEIGHT).as_deref())
    }

    /// Minutes between two tracking syncs.
    pub fn sync_interval_minutes(&self) -> u32 {
        keys::sync_interval_minutes(self.get(SYNC_INTERVAL).as_deref())
    }

    /// Whether settled COD is recorded automatically.
    pub fn cod_auto_record(&self) -> bool {
        is_on(self.get(COD_AUTO_RECORD).as_deref())
    }

    /// The pick-up address with the codes of `shipping_origin_meta`.
    ///
    /// AI-DLC: unit shop-shipping · story US-shop-shipping-address-codes
    pub fn origin(&self) -> ShippingAddress {
        let codes = self
            .get(ORIGIN_META)
            .map_or_else(AddressCodes::default, |raw| codes_from_meta(&raw));
        keys::origin(|key| self.get(key), codes)
    }
}

/// Catalogue codes of a stored `address_meta`, empty when there is none.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-address-codes
pub fn codes_from_meta(raw: &str) -> AddressCodes {
    AddressMeta::from_json(raw).map_or_else(AddressCodes::default, |meta| AddressCodes {
        provider: meta.provider,
        data_version: meta.data_version,
        components: meta.components.into_iter().map(|(key, c)| (key, c.code)).collect(),
    })
}

/// Payment methods collected on delivery (`GP247_SHIPPING_COD_METHODS`, comma separated).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-cod
pub fn cod_methods() -> Vec<String> {
    laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_cod_methods
        .split(',')
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .collect()
}

/// URL of admin path `path`.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
pub fn admin_url(path: &str) -> String {
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    format!("{prefix}/{path}")
}

/// Values of `store` and GLOBAL read straight from `gp247_admin_config` (readiness reads fresh, not the cache).
async fn fresh_values(store: &StoreId) -> laravel::Result<impl Fn(&str) -> Option<String>> {
    let (own, global) = (store.as_str().to_string(), StoreId::global().as_str().to_string());
    let rows: Vec<(String, Option<String>, String)> =
        db::query!("SELECT key, value, store_id FROM gp247_admin_config WHERE store_id IN ({own}, {global})")
            .select_as()
            .await?;
    let mut stored: BTreeMap<String, String> = BTreeMap::new();
    let mut fallback: BTreeMap<String, String> = BTreeMap::new();
    for (key, value, row_store) in rows {
        let value = value.unwrap_or_default().trim().to_string();
        if row_store == own {
            stored.insert(key, value);
        } else {
            fallback.insert(key, value);
        }
    }
    Ok(move |key: &str| {
        stored
            .get(key)
            .filter(|v| !v.is_empty())
            .or_else(|| fallback.get(key))
            .cloned()
    })
}

/// The five shipping checks of `store`; with `provider`, the last one is about that carrier. `overrides` holds values
/// typed on the shipping tab and not saved yet.
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
pub async fn readiness(
    store: &StoreId,
    provider: Option<&str>,
    overrides: &BTreeMap<String, String>,
) -> laravel::Result<Vec<Check>> {
    let read = fresh_values(store).await?;
    let snapshot = laravel::resolve::<ActiveExtensions>().await?.current().await;
    let running = laravel::resolve::<ShippingProviders>().await?.running(store, &snapshot);
    let fact = match provider {
        Some(key) => ProviderFact::Named(running.iter().any(|p| p.id == key)),
        None => ProviderFact::Any(!running.is_empty()),
    };
    let value = |key: &str| overrides.get(key).map(|v| v.trim().to_string()).or_else(|| read(key));
    Ok(checks(value, fact))
}

/// A check as the screens show it.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
#[derive(Debug, Clone, Serialize)]
pub struct CheckView {
    /// Stable key.
    pub key: &'static str,
    /// Outcome.
    pub state: CheckState,
    /// Translated text.
    pub message: String,
    /// Where to fix a failure.
    pub fix_url: Option<String>,
    /// Translated label of the link.
    pub fix_label: Option<String>,
}

/// URL of a fix.
fn fix_url(fix: Fix) -> String {
    admin_url(match fix {
        Fix::ShippingTab => SHIPPING_TAB_PATH,
        Fix::CustomerTab => HUB_PATH,
        Fix::Plugins => PLUGINS_PATH,
    })
}

/// The checks of [`readiness`] translated for a screen; `rates_only` keeps only what a carrier that needs no address
/// depends on (shipping on, the carrier on) — the flat-rate screen of S-Cart PHP.
///
/// # Errors
///
/// Database, container or translation failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
pub async fn readiness_view(
    store: &StoreId,
    provider: Option<&str>,
    overrides: &BTreeMap<String, String>,
    rates_only: bool,
) -> laravel::Result<Vec<CheckView>> {
    let labels = translator().await?;
    Ok(readiness(store, provider, overrides)
        .await?
        .into_iter()
        .filter(|c| !rates_only || matches!(c.key, "shipping_enabled" | "provider_enabled"))
        .map(|c| CheckView {
            key: c.key,
            state: c.state,
            message: labels.get(c.message_key, &[]),
            fix_url: c.fix.map(fix_url),
            fix_label: c.fix.map(|f| labels.get(f.label_key(), &[])),
        })
        .collect())
}
