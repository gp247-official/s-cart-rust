//! Buttons of the "Performance & cache" screen (S-Cart PHP `CacheActionRegistry`): each crate registers what it keeps in
//! the cache and how to have it read again. There is no button emptying the whole cache: sessions, locks and the
//! counters of failed sign-ins live there too.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-performance-cache-screen
// @aidlc-story US-AUI-cache-config-hardening
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use laravel::config::Config;
use laravel::db;

use crate::compat_foundation::application::cache_version::CacheStoreVersion;
use crate::compat_foundation::application::store_directory::STORES_GROUP;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::compat_foundation::infrastructure::translations::CoreTranslations;
use crate::kernel::StoreId;
use crate::plugin_manager::application::records::EXTENSIONS_CACHE_GROUP;
use crate::rbac::application::manage::invalidate as invalidate_grants;

/// Future an action returns.
pub type ActionFuture = Pin<Box<dyn Future<Output = laravel::Result<()>> + Send>>;

/// A button of the screen.
///
/// AI-DLC: unit admin-shell · story US-AUI-performance-cache-screen
#[derive(Clone)]
pub struct CacheAction {
    /// Unique key, posted by the button.
    pub key: &'static str,
    /// Translation key of the name.
    pub label: &'static str,
    /// Translation key of the explanation.
    pub hint: &'static str,
    /// Position (ascending, then key).
    pub order: i32,
    /// Has the data read again; it only moves versions, so nothing else is lost.
    pub run: fn() -> ActionFuture,
}

/// Actions declared by every crate.
#[derive(Clone, Default)]
pub struct CacheActions(Arc<Vec<CacheAction>>);

impl CacheActions {
    /// The actions in the order the screen shows them; of two with one key the later registered counts.
    pub fn list(&self) -> Vec<CacheAction> {
        let mut actions: Vec<CacheAction> = Vec::new();
        for action in self.0.iter() {
            actions.retain(|known| known.key != action.key);
            actions.push(action.clone());
        }
        actions.sort_by_key(|action| (action.order, action.key));
        actions
    }

    /// The action `key`.
    pub fn get(&self, key: &str) -> Option<CacheAction> {
        self.list().into_iter().find(|action| action.key == key)
    }
}

/// Registers `action`; call it in a provider's `config` hook.
///
/// AI-DLC: unit admin-shell · story US-AUI-performance-cache-screen
pub fn cache_action(config: &mut Config, action: CacheAction) {
    let mut actions = config.get::<CacheActions>().cloned().unwrap_or_default();
    Arc::make_mut(&mut actions.0).push(action);
    config.set(actions);
}

/// The core's own action: settings, texts, permissions, stores and the running extensions.
pub fn declare(config: &mut Config) {
    cache_action(
        config,
        CacheAction {
            key: "runtime",
            label: "admin.cache.action_runtime",
            hint: "admin.cache.action_runtime_hint",
            order: 90,
            run: || Box::pin(refresh_runtime()),
        },
    );
}

/// Has every process read the settings, texts, permissions, stores and extensions again.
async fn refresh_runtime() -> laravel::Result<()> {
    let configuration = laravel::resolve::<CoreConfigRepository>().await?;
    let stores: Vec<String> = db::table("gp247_admin_store").pluck::<String>("id").await?;
    configuration.invalidate(&StoreId::global()).await?;
    for store in stores.iter().filter_map(|id| StoreId::parse(id).ok()) {
        configuration.invalidate(&store).await?;
    }
    laravel::resolve::<CoreTranslations>().await?.invalidate().await?;
    invalidate_grants().await?;
    CacheStoreVersion.bump(STORES_GROUP).await?;
    CacheStoreVersion.bump(EXTENSIONS_CACHE_GROUP).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An action `key` at `order` named `label`.
    fn action(key: &'static str, label: &'static str, order: i32) -> CacheAction {
        CacheAction {
            key,
            label,
            hint: "",
            order,
            run: || Box::pin(async { Ok(()) }),
        }
    }

    #[test]
    fn actions_are_ordered_and_a_later_one_replaces_its_namesake() {
        let mut config = Config::default();
        for registered in [
            action("b", "old", 5),
            action("a", "a", 9),
            action("b", "new", 10),
            action("c", "c", 9),
        ] {
            cache_action(&mut config, registered);
        }
        let actions = config.get::<CacheActions>().cloned().unwrap_or_default();
        let shown: Vec<_> = actions.list().iter().map(|a| (a.key, a.label)).collect();
        assert_eq!(shown, [("a", "a"), ("c", "c"), ("b", "new")]);
        assert!(actions.get("d").is_none());
    }
}
