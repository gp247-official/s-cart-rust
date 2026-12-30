//! The one write path of extensions, shared by the admin screens and the command line: stage a package
//! (`lifecycle_staging`), approve its permissions, enable / disable per store, roll back, uninstall, forget an
//! orphan, purge what was never installed. Every operation on one extension runs under an atomic cache lock; every refusal happens before any
//! side effect and is logged.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-story US-PLG-001
// @aidlc-story US-PLG-pre-change-hook
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer
// @aidlc-adr ADR-plugin-manager-declared-permission-approval
// @aidlc-adr ADR-plugin-manager-marketplace-publisher-identity

use super::active::ActiveExtensions;
use super::capabilities::ServiceCapabilities;
use super::config::PluginManagerConfig;
use super::events::{ExtensionChanged, ExtensionChanging, announce_changed, announce_changing};
use super::kinds::{ExtensionKind, version_dir};
pub use super::lifecycle_support::{
    LifecycleError, LifecycleResult, PackageSource, Staged, StagedStatus, leftover_staging,
};
use super::lifecycle_support::{
    blocking, check_presence, log_outcome, read_manifest, remove_versions, stores_of, versions_on_disk,
};
use super::records::{
    Actor, ExtensionRecord, announce_change, clear_pending, delete_managed, find_record, promote_pending, set_active,
    set_flag, set_installed_version,
};
use super::trusted_keys::load_trusted_keys;
use super::verifier::{sha256_hex, verify};
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::domain::errors::ProblemCode;
use crate::plugin_manager::domain::manifest::StoreScope;
use crate::plugin_manager::domain::presence::{Action, Presence, presence, previous_version, versions_to_prune};
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::plugin_manager::domain::version::Version;
use laravel::cache;
use laravel::db;
use laravel::prelude::*;
use std::sync::Arc;

/// Longest time one operation may hold the lock of an extension.
const LOCK_SECONDS: i64 = 600;

/// The lifecycle service.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub struct ExtensionLifecycle {
    active: Arc<ActiveExtensions>,
    config: PluginManagerConfig,
    core_version: Version,
    service_capabilities: ServiceCapabilities,
}

impl ExtensionLifecycle {
    /// Service over the running extensions `active` with `config`; `core_version` is checked against
    /// `requireCore`.
    pub fn new(active: Arc<ActiveExtensions>, config: PluginManagerConfig, core_version: Version) -> Self {
        Self {
            active,
            config,
            core_version,
            service_capabilities: ServiceCapabilities::default(),
        }
    }

    /// The same service, accepting external services for `capabilities`.
    #[must_use]
    pub fn with_service_capabilities(mut self, capabilities: ServiceCapabilities) -> Self {
        self.service_capabilities = capabilities;
        self
    }

    /// Capabilities external services may provide.
    pub fn service_capabilities(&self) -> &ServiceCapabilities {
        &self.service_capabilities
    }

    /// The core version `requireCore` is checked against.
    pub fn core_version(&self) -> &Version {
        &self.core_version
    }

    /// The running extensions.
    pub fn active(&self) -> &Arc<ActiveExtensions> {
        &self.active
    }

    /// Configuration in use.
    pub fn config(&self) -> &PluginManagerConfig {
        &self.config
    }

    /// The kind of `group` that stores `key` (first kind of the group holding it, else the first of the group).
    fn kind_of(
        &self,
        group: ExtensionGroup,
        record: Option<&ExtensionRecord>,
    ) -> LifecycleResult<Arc<dyn ExtensionKind>> {
        let kinds = self.active.kinds();
        record
            .and_then(ExtensionRecord::tier)
            .and_then(|tier| kinds.get(group, tier))
            .or_else(|| kinds.of_group(group).next())
            .cloned()
            .ok_or_else(|| {
                LifecycleError::refused(ProblemCode::NotCompatible, format!("no {} support", group.as_str()))
            })
    }

    /// Runs `operation` holding the lock of `(group, key)`.
    pub(super) async fn locked<T, F, Fut>(&self, group: ExtensionGroup, key: &str, operation: F) -> LifecycleResult<T>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = LifecycleResult<T>>,
    {
        let name = format!("gp247:extension:{}:{key}", group.as_str());
        let outcome = cache::lock(&name, LOCK_SECONDS.seconds())?
            .get(async || Ok(operation().await))
            .await?;
        outcome.unwrap_or_else(|| Err(LifecycleError::refused(ProblemCode::Busy, key)))
    }

    /// Makes the pending version of `(group, key)` run (lock held by the caller).
    pub(super) async fn activate(
        &self,
        group: ExtensionGroup,
        key: &str,
        actor: &Actor,
        action: &str,
    ) -> LifecycleResult<Version> {
        let record = find_record(group, key)
            .await?
            .ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, key))?;
        let pending = record
            .pending()
            .ok_or_else(|| LifecycleError::refused(ProblemCode::ActionNotAllowed, "nothing is pending"))?;
        let kind = self.kind_of(group, Some(&record))?;
        let dir = version_dir(kind.storage(), key, &pending)
            .ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, key))?;
        // WHY: verified again against the keys trusted now, so a key revoked since staging stops activation.
        let keys = load_trusted_keys().await?;
        let verified = blocking(move || verify(&dir, &keys))
            .await?
            .map_err(|error| match error {
                Ok(problems) => LifecycleError::Refused(problems),
                Err(io) => LifecycleError::Failed(io.into()),
            })?;
        if record.pending_checksum.as_deref() != Some(verified.checksum.as_str())
            || record.pending_key_id.as_deref() != Some(verified.key_id.as_str())
        {
            return Err(LifecycleError::refused(ProblemCode::ChecksumMismatch, pending.as_str()));
        }
        let previous = record.active();
        announce_changing(ExtensionChanging {
            group: group.as_str().to_string(),
            key: key.to_string(),
            action: action.to_string(),
            from_version: previous.as_ref().map(|v| v.as_str().to_string()),
            to_version: Some(pending.as_str().to_string()),
        })
        .await;
        let code = read_manifest(kind.storage(), key, &pending).await?.code;
        let first = previous.is_none();
        let approver = actor.admin_id.clone();
        db::transaction(async |_tx| {
            promote_pending(&record, approver.as_deref()).await?;
            if first {
                set_flag(group, &code, key, &StoreId::global(), true).await?;
            }
            set_installed_version(key, &pending).await?;
            Ok(())
        })
        .await?;
        self.after_change(&[StoreId::global()]).await;
        // WHY not `?`: the new version already runs; old files left behind are not a failed update.
        match versions_on_disk(kind.as_ref(), key).await {
            Ok(on_disk) => {
                let old = versions_to_prune(&on_disk, &pending, None, self.config.keep());
                remove_versions(&kind, key, old).await;
            }
            Err(error) => tracing::warn!(%error, extension = key, "old extension versions were not looked for"),
        }
        announce_changed(ExtensionChanged {
            group: group.as_str().to_string(),
            key: key.to_string(),
            action: action.to_string(),
            from_version: previous.map(|v| v.as_str().to_string()),
            to_version: Some(pending.as_str().to_string()),
        })
        .await;
        Ok(pending)
    }

    /// Announces a committed change and refreshes this process at once.
    pub(super) async fn after_change(&self, stores: &[StoreId]) {
        announce_change(stores).await;
        self.active.expire();
    }

    /// The record, the kind and the presence of `(group, key)`.
    async fn state(
        &self,
        group: ExtensionGroup,
        key: &str,
    ) -> LifecycleResult<(Option<ExtensionRecord>, Arc<dyn ExtensionKind>, Vec<Version>, Presence)> {
        let record = find_record(group, key).await?;
        let kind = self.kind_of(group, record.as_ref())?;
        let on_disk = versions_on_disk(kind.as_ref(), key).await?;
        let state = presence(record.as_ref().map(ExtensionRecord::view).as_ref(), &on_disk);
        Ok((record, kind, on_disk, state))
    }

    /// Approves the pending version of `(group, key)`; `shown_hash` must be the hash of the permissions the
    /// administrator saw.
    ///
    /// # Errors
    ///
    /// `approval_stale` when the pending permissions changed; presence refusals; `checksum_mismatch` when the
    /// stored files were altered.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
    pub async fn approve(
        &self,
        group: ExtensionGroup,
        key: &str,
        shown_hash: &str,
        actor: &Actor,
    ) -> LifecycleResult<Version> {
        if self.is_service(group, key).await? {
            return self.approve_service(key, shown_hash, actor).await;
        }
        let result = self
            .locked(group, key, async || {
                let (record, kind, _, state) = self.state(group, key).await?;
                let has_pending = record.as_ref().is_some_and(|r| r.pending_version.is_some());
                check_presence(group, key, kind.as_ref(), (state, Action::Approve, has_pending)).await?;
                if record.as_ref().and_then(|r| r.pending_permissions_hash.as_deref()) != Some(shown_hash) {
                    return Err(LifecycleError::refused(ProblemCode::ApprovalStale, key));
                }
                self.activate(group, key, actor, "approve").await
            })
            .await;
        let version = result.as_ref().ok().map(|v| v.as_str().to_string());
        log_outcome(
            actor,
            "approved",
            (group.as_str(), key, version.as_deref()),
            None,
            &result,
        )
        .await;
        result
    }

    /// Drops the version of `(group, key)` waiting for approval; the running version (if any) goes on.
    ///
    /// # Errors
    ///
    /// `action_not_allowed` when nothing is pending; presence refusals.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
    pub async fn reject_pending(&self, group: ExtensionGroup, key: &str, actor: &Actor) -> LifecycleResult<()> {
        if self.is_service(group, key).await? {
            return self.reject_service(key, actor).await;
        }
        let result = self
            .locked(group, key, async || {
                let (record, kind, _, _) = self.state(group, key).await?;
                let pending = record
                    .as_ref()
                    .and_then(ExtensionRecord::pending)
                    .ok_or_else(|| LifecycleError::refused(ProblemCode::ActionNotAllowed, "nothing is pending"))?;
                clear_pending(group, key).await?;
                remove_versions(&kind, key, vec![pending]).await;
                Ok(())
            })
            .await;
        log_outcome(actor, "discarded", (group.as_str(), key, None), None, &result).await;
        result
    }

    /// Enables or disables `(group, key)` globally (`store = None`) or for one store (store-scoped extensions).
    ///
    /// # Errors
    ///
    /// Presence refusals; `action_not_allowed` for a store row of a global extension; the kind's block reason
    /// (`template_in_use`, `extension_protected`) when disabling.
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-per-store-plugin-enable-list
    pub async fn set_enabled(
        &self,
        group: ExtensionGroup,
        key: &str,
        store: Option<&StoreId>,
        enabled: bool,
        actor: &Actor,
    ) -> LifecycleResult<()> {
        if self.is_bundled(group, key) {
            return self.set_bundled_enabled(key, store, enabled, actor).await;
        }
        if self.is_service(group, key).await? {
            return self.set_service_enabled(key, store, enabled, actor).await;
        }
        let action = if enabled { Action::Enable } else { Action::Disable };
        let result = self
            .locked(group, key, async || {
                let (record, kind, _, state) = self.state(group, key).await?;
                check_presence(group, key, kind.as_ref(), (state, action, false)).await?;
                let version = record
                    .as_ref()
                    .and_then(ExtensionRecord::active)
                    .ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, key))?;
                let manifest = read_manifest(kind.storage(), key, &version).await?;
                if store.is_some() && manifest.store_scope == StoreScope::Global {
                    return Err(LifecycleError::refused(
                        ProblemCode::ActionNotAllowed,
                        "the extension is not store-scoped",
                    ));
                }
                if !enabled && let Some(problem) = kind.block_reason(key, action).await {
                    return Err(problem.into());
                }
                let target = store.cloned().unwrap_or_else(StoreId::global);
                set_flag(group, &manifest.code, key, &target, enabled).await?;
                self.after_change(&[target]).await;
                announce_changed(ExtensionChanged {
                    group: group.as_str().to_string(),
                    key: key.to_string(),
                    action: action.as_str().to_string(),
                    from_version: Some(version.as_str().to_string()),
                    to_version: Some(version.as_str().to_string()),
                })
                .await;
                Ok(())
            })
            .await;
        let name = if enabled { "enabled" } else { "disabled" };
        log_outcome(actor, name, (group.as_str(), key, None), store, &result).await;
        result
    }

    /// Serves the previous version still on disk again (its signature, checksums and permissions are checked).
    ///
    /// # Errors
    ///
    /// `action_not_allowed` without a previous version; `approval_stale` when its permissions differ from the
    /// approved ones; integrity refusals; presence refusals.
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-local-update-data-converge
    pub async fn rollback(&self, group: ExtensionGroup, key: &str, actor: &Actor) -> LifecycleResult<Version> {
        let result = self
            .locked(group, key, async || {
                let (record, kind, on_disk, state) = self.state(group, key).await?;
                check_presence(group, key, kind.as_ref(), (state, Action::Rollback, false)).await?;
                let record = record.ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, key))?;
                let active = record
                    .active()
                    .ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, key))?;
                let previous = previous_version(&on_disk, &active)
                    .filter(|v| Some(v) != record.pending().as_ref())
                    .ok_or_else(|| LifecycleError::refused(ProblemCode::ActionNotAllowed, "no previous version"))?;
                let dir = version_dir(kind.storage(), key, &previous)
                    .ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, key))?;
                let keys = load_trusted_keys().await?;
                let verified = blocking(move || verify(&dir, &keys))
                    .await?
                    .map_err(|error| match error {
                        Ok(problems) => LifecycleError::Refused(problems),
                        Err(io) => LifecycleError::Failed(io.into()),
                    })?;
                let manifest = read_manifest(kind.storage(), key, &previous).await?;
                let hash = sha256_hex(manifest.permissions.canonical().as_bytes());
                if record.permissions_hash.as_deref() != Some(hash.as_str()) {
                    return Err(LifecycleError::refused(ProblemCode::ApprovalStale, previous.as_str()));
                }
                announce_changing(ExtensionChanging {
                    group: group.as_str().to_string(),
                    key: key.to_string(),
                    action: Action::Rollback.as_str().to_string(),
                    from_version: Some(active.as_str().to_string()),
                    to_version: Some(previous.as_str().to_string()),
                })
                .await;
                db::transaction(async |_tx| {
                    set_active(group, key, &previous, &verified.checksum, &verified.key_id).await?;
                    set_installed_version(key, &previous).await?;
                    Ok(())
                })
                .await?;
                self.after_change(&[StoreId::global()]).await;
                announce_changed(ExtensionChanged {
                    group: group.as_str().to_string(),
                    key: key.to_string(),
                    action: Action::Rollback.as_str().to_string(),
                    from_version: Some(active.as_str().to_string()),
                    to_version: Some(previous.as_str().to_string()),
                })
                .await;
                Ok(previous)
            })
            .await;
        let version = result.as_ref().ok().map(|v| v.as_str().to_string());
        log_outcome(
            actor,
            "rolled_back",
            (group.as_str(), key, version.as_deref()),
            None,
            &result,
        )
        .await;
        result
    }

    /// Uninstalls `(group, key)`: removes what the core manages and every version directory; `<Key>_<param>`
    /// settings and the log stay.
    ///
    /// # Errors
    ///
    /// Presence refusals; the kind's block reason (`template_in_use`, `extension_protected`).
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-001
    pub async fn uninstall(&self, group: ExtensionGroup, key: &str, actor: &Actor) -> LifecycleResult<()> {
        // WHY not when a package has the same key: it came before the build that brought the plugin, and only it can go.
        if self.is_bundled(group, key) && find_record(group, key).await?.is_none() {
            // WHY: bundled plugins are code in the binary; they are turned off, never uninstalled.
            return Err(LifecycleError::refused(
                ProblemCode::ActionNotAllowed,
                "a bundled plugin is turned off",
            ));
        }
        if self.is_service(group, key).await? {
            return self.remove_service(key, actor).await;
        }
        let result = self
            .locked(group, key, async || {
                let (record, kind, on_disk, state) = self.state(group, key).await?;
                check_presence(group, key, kind.as_ref(), (state, Action::Uninstall, false)).await?;
                if let Some(problem) = kind.block_reason(key, Action::Uninstall).await {
                    return Err(problem.into());
                }
                let from = record.as_ref().and_then(|r| r.active_version.clone());
                announce_changing(ExtensionChanging {
                    group: group.as_str().to_string(),
                    key: key.to_string(),
                    action: Action::Uninstall.as_str().to_string(),
                    from_version: from.clone(),
                    to_version: None,
                })
                .await;
                let stores = db::transaction(async |_tx| delete_managed(group, key).await).await?;
                remove_versions(&kind, key, on_disk).await;
                self.after_change(&stores_of(&stores)).await;
                announce_changed(ExtensionChanged {
                    group: group.as_str().to_string(),
                    key: key.to_string(),
                    action: Action::Uninstall.as_str().to_string(),
                    from_version: from,
                    to_version: None,
                })
                .await;
                Ok(())
            })
            .await;
        log_outcome(actor, "uninstalled", (group.as_str(), key, None), None, &result).await;
        result
    }

    /// Forgets an orphan (record without its source): deletes what the core manages, in one transaction.
    ///
    /// # Errors
    ///
    /// `action_not_allowed` / `not_found` when it is not an orphan.
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-orphan-forget-registration
    pub async fn forget(&self, group: ExtensionGroup, key: &str, actor: &Actor) -> LifecycleResult<()> {
        let result = self
            .locked(group, key, async || {
                let (_, kind, _, state) = self.state(group, key).await?;
                // WHY: the guard runs first, as for uninstalling (PHP forgetOrphan): a protected extension or a
                // template a store uses keeps its registration even without files.
                if let Some(problem) = kind.block_reason(key, Action::Uninstall).await {
                    return Err(problem.into());
                }
                check_presence(group, key, kind.as_ref(), (state, Action::Forget, false)).await?;
                let stores = db::transaction(async |_tx| delete_managed(group, key).await).await?;
                self.after_change(&stores_of(&stores)).await;
                Ok(())
            })
            .await;
        log_outcome(actor, "forgotten", (group.as_str(), key, None), None, &result).await;
        result
    }

    /// Deletes the version directories of `(group, key)` that were never installed (`local_only`).
    ///
    /// # Errors
    ///
    /// Presence refusals (an installed extension is uninstalled, not purged).
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-remove-not-installed
    pub async fn purge(&self, group: ExtensionGroup, key: &str, actor: &Actor) -> LifecycleResult<()> {
        let result = self
            .locked(group, key, async || {
                let (_, kind, on_disk, state) = self.state(group, key).await?;
                check_presence(group, key, kind.as_ref(), (state, Action::Purge, false)).await?;
                remove_versions(&kind, key, on_disk).await;
                Ok(())
            })
            .await;
        log_outcome(actor, "purged", (group.as_str(), key, None), None, &result).await;
        result
    }

    /// Deletes staging directories left by interrupted operations (older than one hour); returns how many.
    ///
    /// # Errors
    ///
    /// File system failures.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
    pub async fn purge_staging(&self) -> LifecycleResult<usize> {
        let root = self.config.staging_dir();
        blocking(move || leftover_staging(&root, true)).await
    }
}
