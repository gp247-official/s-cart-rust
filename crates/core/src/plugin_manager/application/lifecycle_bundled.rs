//! Turning bundled plugins (P4) on and off, through the same lock, events and log as the other tiers. Bundled
//! plugins are official code in the binary: no package, no permission approval, never uninstalled — only their
//! `gp247_admin_config` flag changes (ADR-plugin-manager-bundled-plugin-toggle §5).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events

use super::events::{ExtensionChanged, ExtensionChanging, announce_changed, announce_changing};
use super::lifecycle::ExtensionLifecycle;
use super::lifecycle_support::{LifecycleError, LifecycleResult, log_outcome};
use super::records::{Actor, installed_version, set_flag, set_installed_version};
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::domain::errors::ProblemCode;
use crate::plugin_manager::domain::manifest::StoreScope;
use crate::plugin_manager::domain::presence::Action;
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::plugin_manager::domain::version::Version;

impl ExtensionLifecycle {
    /// Whether `(group, key)` is a bundled plugin of this binary.
    pub fn is_bundled(&self, group: ExtensionGroup, key: &str) -> bool {
        group == ExtensionGroup::Plugins && self.active().bundled().get(key).is_some()
    }

    /// Records the version of this binary as the data version of every bundled plugin that has an older one recorded;
    /// `gp247:update` calls it once the plugins' install steps ran. Returns `(key, from, to)` of each change.
    ///
    /// # Errors
    ///
    /// Database failures.
    ///
    /// AI-DLC: unit installer-deploy · story US-CLI-upgrade-migration-delivery
    pub async fn record_bundled_versions(&self) -> laravel::Result<Vec<(String, String, String)>> {
        let mut changes = Vec::new();
        for manifest in self
            .active()
            .bundled()
            .all()
            .iter()
            .filter_map(|plugin| plugin.manifest())
        {
            let key = manifest.key.as_str();
            let version = manifest.version.as_str();
            if let Some(recorded) = installed_version(key).await?
                // WHY not when it is newer: after going back to an older release the data stays in its newer form.
                && Version::parse(&recorded).is_none_or(|recorded| recorded < manifest.version)
            {
                set_installed_version(key, &manifest.version).await?;
                changes.push((key.to_string(), recorded, version.to_string()));
            }
        }
        Ok(changes)
    }

    /// Turns the bundled plugin `key` on or off globally (`store = None`) or for one store (store-scoped plugins).
    /// Turning it on the first time records its version as the data version (`<Key>_installed_version`).
    ///
    /// # Errors
    ///
    /// `not_found` for a key that is not bundled in this binary; `action_not_allowed` for a store row of a
    /// global plugin; `busy` while another operation holds the plugin.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
    pub async fn set_bundled_enabled(
        &self,
        key: &str,
        store: Option<&StoreId>,
        enabled: bool,
        actor: &Actor,
    ) -> LifecycleResult<()> {
        let group = ExtensionGroup::Plugins;
        let action = if enabled { Action::Enable } else { Action::Disable };
        let result = self
            .locked(group, key, async || {
                let manifest = self
                    .active()
                    .bundled()
                    .get(key)
                    .and_then(|p| p.manifest().cloned())
                    .ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, key))?;
                if store.is_some() && manifest.store_scope == StoreScope::Global {
                    return Err(LifecycleError::refused(
                        ProblemCode::ActionNotAllowed,
                        "the extension is not store-scoped",
                    ));
                }
                let version = manifest.version.as_str().to_string();
                let change = |name: &str| ExtensionChanged {
                    group: group.as_str().to_string(),
                    key: key.to_string(),
                    action: name.to_string(),
                    from_version: Some(version.clone()),
                    to_version: Some(version.clone()),
                };
                let changing = change(action.as_str());
                announce_changing(ExtensionChanging {
                    group: changing.group,
                    key: changing.key,
                    action: changing.action,
                    from_version: changing.from_version,
                    to_version: changing.to_version,
                })
                .await;
                let target = store.cloned().unwrap_or_else(StoreId::global);
                laravel::db::transaction(async |_tx| {
                    if enabled && installed_version(key).await?.is_none() {
                        set_installed_version(key, &manifest.version).await?;
                    }
                    set_flag(group, &manifest.code, key, &target, enabled).await?;
                    Ok(())
                })
                .await?;
                self.after_change(&[target]).await;
                announce_changed(change(action.as_str())).await;
                Ok(())
            })
            .await;
        let name = if enabled { "enabled" } else { "disabled" };
        log_outcome(actor, name, (group.as_str(), key, None), store, &result).await;
        result
    }
}
