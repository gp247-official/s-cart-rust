//! Payment readiness of a store (S-Cart PHP `PaymentSettings::readiness`): read fresh from the configuration table,
//! never from a gateway.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-plugin-readiness-check

use gp247_core::admin_shell::application::translator::translator;
use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::application::active::ActiveExtensions;
use gp247_core::plugin_manager::application::active::ActiveSnapshot;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::plugin_manager::infrastructure::handlers::admin_url;
use laravel::db;
use serde::Serialize;

use crate::payment_request::domain::readiness::{Check, CheckState, Fix, checks};
use crate::shop_admin::application::shop_config::SHOP_CONFIG_PATH;
use crate::shop_shipping::application::settings::PLUGINS_PATH;

/// Configuration key of the payment step at checkout.
pub const USE_PAYMENT: &str = "use_payment";
/// Configuration group of plugin switches.
const PLUGINS_GROUP: &str = "Plugins";

/// One stored value of a configuration key.
#[derive(db::FromRow)]
struct ConfigValue {
    store_id: String,
    value: String,
}

/// A stored configuration value of `store`, or the global one when the store has none (empty when neither).
async fn fresh(key: &str, store: &StoreId, group: Option<&str>) -> laravel::Result<String> {
    let store = store.as_str().to_string();
    let global = StoreId::GLOBAL.to_string();
    let group = group.map(str::to_string);
    let rows = db::query!(
        "SELECT store_id, COALESCE(value, '') AS value FROM gp247_admin_config
         WHERE key = {key} AND store_id IN ({store}, {global}) AND ({group}::text IS NULL OR \"group\" = {group}::text)"
    )
    .select_as::<ConfigValue>()
    .await?;
    let value_of = |id: &str| {
        rows.iter()
            .find(|row| row.store_id == id)
            .map(|row| row.value.trim().to_string())
            .unwrap_or_default()
    };
    let own = value_of(&store);
    Ok(if own.is_empty() { value_of(&global) } else { own })
}

/// Readiness of `store`; with `provider`, also whether that payment plugin is switched on for the store (an external
/// service: whether it runs for the store).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-plugin-readiness-check
pub async fn readiness(
    store: &StoreId,
    provider: Option<&str>,
    snapshot: &ActiveSnapshot,
) -> laravel::Result<Vec<Check>> {
    let use_payment = fresh(USE_PAYMENT, store, None).await?;
    let provider_enabled = match provider {
        Some(key) if snapshot.service(key).is_some() => Some(snapshot.is_enabled(ExtensionGroup::Plugins, key, store)),
        Some(key) => Some(fresh(key, store, Some(PLUGINS_GROUP)).await? == "1"),
        None => None,
    };
    Ok(checks(&use_payment, provider_enabled))
}

/// A check as the screens show it.
///
/// AI-DLC: unit payment-request · story US-payment-request-plugin-readiness-check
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
    match fix {
        Fix::OrderSettings => format!("{}?tab=order", admin_url(SHOP_CONFIG_PATH)),
        Fix::Plugins => admin_url(PLUGINS_PATH),
    }
}

/// The checks of [`readiness`] translated for the settings screen of a payment plugin.
///
/// # Errors
///
/// Database, container or translation failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-plugin-readiness-check
pub async fn readiness_view(store: &StoreId, provider: Option<&str>) -> laravel::Result<Vec<CheckView>> {
    let labels = translator().await?;
    let snapshot = laravel::resolve::<ActiveExtensions>().await?.current().await;
    Ok(readiness(store, provider, &snapshot)
        .await?
        .into_iter()
        .map(|check| CheckView {
            key: check.key,
            state: check.state,
            message: labels.get(check.message_key, &[]),
            fix_url: check.fix.map(fix_url),
            fix_label: check.fix.map(|fix| labels.get(fix.label_key(), &[])),
        })
        .collect())
}
