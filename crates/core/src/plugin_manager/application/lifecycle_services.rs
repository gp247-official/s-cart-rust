//! Lifecycle of external service plugins (P2), on the same lock, events and log as the packaged tiers: register
//! (fetch the signed `/manifest`, check the tier and every capability version, store it pending with the shared
//! key), approve (the administrator saw the permissions and capabilities), refresh the manifest, change the key or
//! the address, enable / disable, remove (ADR-plugin-manager-service-registration-and-health §2–§4, §8).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-service-registration-and-health
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events

use std::fmt;

use laravel::db;

use super::events::{ExtensionChanged, ExtensionChanging, announce_changed, announce_changing};
use super::lifecycle::ExtensionLifecycle;
use super::lifecycle_support::{LifecycleError, LifecycleResult, log_outcome};
use super::ownership::check_ownership;
use super::records::{
    Actor, ExtensionRecord, PendingVersion, clear_pending, delete_managed, find_record, promote_pending, save_pending,
    set_flag, set_installed_version,
};
use super::service_client::{ExternalServiceClient, ServiceCall, ServiceCallError, ServiceTarget, check_url};
use super::service_handle::read_secret;
use super::service_records::{
    ServiceEndpointInput, clear_pending_manifest, delete_service, find_service, promote_service_manifest,
    save_pending_service, save_secret, set_endpoint,
};
use super::verifier::sha256_hex;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::application::service_signature::valid_secret;
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::manifest::{Manifest, StoreScope, parse};
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use crate::plugin_manager::domain::version::core_in_ranges;

/// Path of the manifest endpoint under a service's base URL.
pub const MANIFEST_PATH: &str = "/manifest";
/// Time limit of a manifest fetch, in milliseconds.
const MANIFEST_TIMEOUT_MS: u64 = 10_000;
/// Signing key id stored for services (they are not packages).
const SERVICE_KEY_ID: &str = "service";

/// What an administrator enters to register a service. The shared key never appears in `Debug`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Clone)]
pub struct ServiceRegistration {
    /// Base URL.
    pub base_url: String,
    /// Shared key issued by the service.
    pub secret: String,
    /// The service lives on a private network (same server, Compose network).
    pub allow_private_network: bool,
}

impl fmt::Debug for ServiceRegistration {
    /// Lists the registration with the shared key redacted.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceRegistration")
            .field("base_url", &self.base_url)
            .field("secret", &"<redacted>")
            .field("allow_private_network", &self.allow_private_network)
            .finish()
    }
}

/// A service whose manifest was read: waiting for approval, or running at once (same approval hash).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceStaged {
    /// Service key.
    pub key: String,
    /// Manifest version.
    pub version: String,
    /// Approval hash of the permissions and capabilities shown to the administrator.
    pub hash: String,
    /// Already running (nothing new to approve).
    pub active: bool,
}

/// Hash an administrator approves: permissions and capabilities of the manifest.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub fn approval_hash(manifest: &Manifest) -> String {
    let mut capabilities: Vec<String> = manifest
        .capabilities
        .iter()
        .map(|c| format!("{}@{}:{}", c.name, c.version, c.features.join(",")))
        .collect();
    capabilities.sort();
    sha256_hex(format!("{}\n{}", manifest.permissions.canonical(), capabilities.join(";")).as_bytes())
}

/// A refusal with one problem.
fn refused(code: ProblemCode, detail: impl Into<String>) -> LifecycleError {
    LifecycleError::refused(code, detail)
}

/// Problem code of a failed call.
fn call_problem(error: &ServiceCallError) -> LifecycleError {
    let code = match error {
        ServiceCallError::Blocked => ProblemCode::ServiceAddressBlocked,
        ServiceCallError::Unreachable | ServiceCallError::Status(_) => ProblemCode::ServiceUnreachable,
        ServiceCallError::BadResponse => ProblemCode::ServiceBadResponse,
    };
    refused(code, error.code())
}

impl ExtensionLifecycle {
    /// Whether `(group, key)` is a registered external service.
    ///
    /// # Errors
    ///
    /// Database failures.
    pub async fn is_service(&self, group: ExtensionGroup, key: &str) -> LifecycleResult<bool> {
        Ok(group == ExtensionGroup::Plugins
            && find_record(group, key)
                .await?
                .is_some_and(|r| r.tier() == Some(Tier::Service)))
    }

    /// Fetches and checks the manifest of the service at `base_url` with `secret`.
    async fn fetch_manifest(
        &self,
        name: &str,
        base_url: &str,
        allow_private_network: bool,
        secret: &str,
    ) -> LifecycleResult<(Manifest, String)> {
        check_url(base_url, allow_private_network).map_err(|e| call_problem(&e))?;
        let client = laravel::resolve::<ExternalServiceClient>().await?;
        let target = ServiceTarget::new(name, base_url, allow_private_network, secret.to_string());
        let call = ServiceCall::get(MANIFEST_PATH).timeout_ms(MANIFEST_TIMEOUT_MS);
        let call = ServiceCall {
            idempotent: false,
            ..call
        };
        let response = client.send(&target, &call).await.map_err(|e| call_problem(&e))?;
        let text =
            serde_json::to_string(&response.body).map_err(|_| refused(ProblemCode::ServiceBadResponse, "body"))?;
        let manifest = parse(text.as_bytes()).map_err(LifecycleError::Refused)?.manifest;
        self.check_service_manifest(&manifest)?;
        Ok((manifest, text))
    }

    /// Tier, group, core range and capability versions of a service manifest.
    fn check_service_manifest(&self, manifest: &Manifest) -> LifecycleResult<()> {
        if manifest.tier != Tier::Service || manifest.group != ExtensionGroup::Plugins {
            return Err(refused(
                ProblemCode::TypeMismatch,
                "a service manifest has tier service in Plugins",
            ));
        }
        if !manifest.require_core.is_empty() && !core_in_ranges(&manifest.require_core, self.core_version()) {
            return Err(refused(ProblemCode::NotCompatible, "requireCore"));
        }
        let mut problems = Vec::new();
        for capability in &manifest.capabilities {
            match self
                .service_capabilities()
                .accepts(&capability.name, capability.version)
            {
                None => problems.push(PackageProblem::new(ProblemCode::CapabilityUnknown, &capability.name)),
                Some(false) => problems.push(PackageProblem::new(
                    ProblemCode::CapabilityVersionUnsupported,
                    format!("{}@{}", capability.name, capability.version),
                )),
                Some(true) => {}
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(LifecycleError::Refused(problems))
        }
    }

    /// Registers a service: reads its signed manifest, checks it, and stores it waiting for approval with its
    /// shared key.
    ///
    /// # Errors
    ///
    /// `service_secret_invalid`, `service_address_blocked`, `service_unreachable`, `service_bad_response`, manifest
    /// problems, `capability_unknown` / `capability_version_unsupported`, `key_reserved` when the key belongs to
    /// another extension, `already_installed` for a registered service (refresh it instead).
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
    pub async fn register_service(&self, input: &ServiceRegistration, actor: &Actor) -> LifecycleResult<ServiceStaged> {
        let result = self.register_service_inner(input).await;
        let target = result.as_ref().map(|s| (s.key.clone(), s.version.clone())).ok();
        let (key, version) = target.unwrap_or_default();
        log_outcome(
            actor,
            "service_registered",
            (
                ExtensionGroup::Plugins.as_str(),
                &key,
                Some(version.as_str()).filter(|v| !v.is_empty()),
            ),
            None,
            &result,
        )
        .await;
        result
    }

    /// [`Self::register_service`] without the log.
    async fn register_service_inner(&self, input: &ServiceRegistration) -> LifecycleResult<ServiceStaged> {
        if !valid_secret(&input.secret) {
            return Err(refused(ProblemCode::ServiceSecretInvalid, "secret"));
        }
        let probe = format!("pending-{}", laravel::str::uuid().simple());
        let (manifest, text) = self
            .fetch_manifest(&probe, &input.base_url, input.allow_private_network, &input.secret)
            .await?;
        let key = manifest.key.clone();
        if self.is_bundled(ExtensionGroup::Plugins, &key) {
            return Err(refused(ProblemCode::KeyReserved, key));
        }
        self.locked(ExtensionGroup::Plugins, &key, async || {
            if let Some(record) = find_record(ExtensionGroup::Plugins, &key).await? {
                let code = if record.tier() == Some(Tier::Service) {
                    ProblemCode::AlreadyInstalled
                } else {
                    ProblemCode::KeyReserved
                };
                return Err(refused(code, key.clone()));
            }
            check_ownership(&manifest).await?;
            let sealed = laravel::resolve::<CoreConfigRepository>()
                .await?
                .seal(&input.secret)
                .map_err(|_| refused(ProblemCode::ServiceSecretInvalid, "GP247_SECRET_KEY"))?;
            let endpoint = (input.base_url.trim_end_matches('/'), input.allow_private_network);
            let hash = save_pending_manifest(&manifest, &text, endpoint, Some(&sealed)).await?;
            Ok(ServiceStaged {
                key: key.clone(),
                version: manifest.version.as_str().to_string(),
                hash,
                active: false,
            })
        })
        .await
    }

    /// Approves the pending manifest of service `key`; `shown_hash` must be the hash the administrator saw. The
    /// first approval turns the service on globally.
    ///
    /// # Errors
    ///
    /// `not_found`; `action_not_allowed` when nothing is pending; `approval_stale` when the hash differs.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
    pub async fn approve_service(
        &self,
        key: &str,
        shown_hash: &str,
        actor: &Actor,
    ) -> LifecycleResult<crate::plugin_manager::domain::version::Version> {
        let group = ExtensionGroup::Plugins;
        let result = self
            .locked(group, key, async || {
                let record = service_record(key).await?;
                let pending = record
                    .pending()
                    .ok_or_else(|| refused(ProblemCode::ActionNotAllowed, "nothing is pending"))?;
                if record.pending_permissions_hash.as_deref() != Some(shown_hash) {
                    return Err(refused(ProblemCode::ApprovalStale, key));
                }
                let row = find_service(key)
                    .await?
                    .ok_or_else(|| refused(ProblemCode::NotFound, key))?;
                let manifest_text = row
                    .pending_manifest
                    .clone()
                    .ok_or_else(|| refused(ProblemCode::ActionNotAllowed, "nothing is pending"))?;
                self.activate_service(&record, &manifest_text, actor).await?;
                Ok(pending)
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

    /// Makes the pending manifest of `record` the running one (lock held by the caller).
    async fn activate_service(
        &self,
        record: &ExtensionRecord,
        manifest_text: &str,
        actor: &Actor,
    ) -> LifecycleResult<()> {
        let key = record.key.as_str();
        let first = record.active_version.is_none();
        let change = |action: &str| ExtensionChanged {
            group: record.group.clone(),
            key: key.to_string(),
            action: action.to_string(),
            from_version: record.active_version.clone(),
            to_version: record.pending_version.clone(),
        };
        let changing = change("approve");
        announce_changing(ExtensionChanging {
            group: changing.group,
            key: changing.key,
            action: changing.action,
            from_version: changing.from_version,
            to_version: changing.to_version,
        })
        .await;
        let version = record
            .pending()
            .ok_or_else(|| refused(ProblemCode::ActionNotAllowed, key))?;
        let code = parse(manifest_text.as_bytes())
            .map(|p| p.manifest.code)
            .unwrap_or_default();
        db::transaction(async |_tx| {
            promote_pending(record, actor.admin_id.as_deref()).await?;
            promote_service_manifest(key, manifest_text).await?;
            set_installed_version(key, &version).await?;
            if first {
                set_flag(ExtensionGroup::Plugins, &code, key, &StoreId::global(), true).await?;
            }
            Ok(())
        })
        .await?;
        self.after_change(&[StoreId::global()]).await;
        announce_changed(change("approve")).await;
        Ok(())
    }

    /// Reads the manifest of service `key` again; the same permissions and capabilities run at once, others wait
    /// for approval while the approved manifest keeps running.
    ///
    /// # Errors
    ///
    /// As [`Self::register_service`] for the fetch and the checks; `service_secret_unreadable`; `not_found`.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
    pub async fn refresh_service(&self, key: &str, actor: &Actor) -> LifecycleResult<ServiceStaged> {
        let group = ExtensionGroup::Plugins;
        let result = self
            .locked(group, key, async || {
                let record = service_record(key).await?;
                let row = find_service(key)
                    .await?
                    .ok_or_else(|| refused(ProblemCode::NotFound, key))?;
                let secret = read_secret(key)
                    .await
                    .ok_or_else(|| refused(ProblemCode::ServiceSecretUnreadable, key))?;
                let (manifest, text) = self
                    .fetch_manifest(key, &row.base_url, row.allow_private_network, &secret)
                    .await?;
                if manifest.key != key {
                    return Err(refused(ProblemCode::KeyMismatch, manifest.key));
                }
                let endpoint = (row.base_url.as_str(), row.allow_private_network);
                let hash = save_pending_manifest(&manifest, &text, endpoint, None).await?;
                let same = record.active_version.is_some() && record.permissions_hash.as_deref() == Some(hash.as_str());
                if same {
                    let refreshed = service_record(key).await?;
                    self.activate_service(&refreshed, &text, actor).await?;
                }
                Ok(ServiceStaged {
                    key: key.to_string(),
                    version: manifest.version.as_str().to_string(),
                    hash,
                    active: same,
                })
            })
            .await;
        log_outcome(actor, "service_updated", (group.as_str(), key, None), None, &result).await;
        result
    }

    /// Replaces the shared key of service `key` after checking the service accepts it (`/manifest` signed with
    /// the new key).
    ///
    /// # Errors
    ///
    /// `service_secret_invalid`; `service_secret_unchanged`; `key_mismatch` when another service answers; fetch problems;
    /// `not_found`.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
    pub async fn set_service_secret(&self, key: &str, secret: &str, actor: &Actor) -> LifecycleResult<()> {
        let group = ExtensionGroup::Plugins;
        let result = self
            .locked(group, key, async || {
                service_record(key).await?;
                if !valid_secret(secret) {
                    return Err(refused(ProblemCode::ServiceSecretInvalid, "secret"));
                }
                // WHY refused: whoever replaces a key wants the old one gone; saying "replaced" would hide that it is not.
                if read_secret(key).await.is_some_and(|saved| saved == secret) {
                    return Err(refused(
                        ProblemCode::ServiceSecretUnchanged,
                        "is it still in .env? use --stdin",
                    ));
                }
                let row = find_service(key)
                    .await?
                    .ok_or_else(|| refused(ProblemCode::NotFound, key))?;
                let (manifest, _) = self
                    .fetch_manifest(key, &row.base_url, row.allow_private_network, secret)
                    .await?;
                // WHY: whoever answers there with this key may be another service by now.
                if manifest.key != key {
                    return Err(refused(ProblemCode::KeyMismatch, manifest.key));
                }
                let repository = laravel::resolve::<CoreConfigRepository>().await?;
                let sealed = repository
                    .seal(secret)
                    .map_err(|_| refused(ProblemCode::ServiceSecretInvalid, "GP247_SECRET_KEY"))?;
                save_secret(key, &sealed).await?;
                if let Err(error) = repository.invalidate(&StoreId::global()).await {
                    tracing::warn!(%error, "could not announce a configuration change");
                }
                Ok(())
            })
            .await;
        log_outcome(actor, "service_updated", (group.as_str(), key, None), None, &result).await;
        result
    }

    /// Moves service `key` to `base_url`, or changes whether it may live on a private network, after checking it
    /// answers there.
    ///
    /// # Errors
    ///
    /// Fetch problems; `key_mismatch` when another service answers; `service_secret_unreadable`; `not_found`.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
    pub async fn set_service_endpoint(
        &self,
        key: &str,
        base_url: &str,
        allow_private_network: bool,
        actor: &Actor,
    ) -> LifecycleResult<()> {
        let group = ExtensionGroup::Plugins;
        let result = self
            .locked(group, key, async || {
                service_record(key).await?;
                let secret = read_secret(key)
                    .await
                    .ok_or_else(|| refused(ProblemCode::ServiceSecretUnreadable, key))?;
                let (manifest, _) = self
                    .fetch_manifest(key, base_url, allow_private_network, &secret)
                    .await?;
                if manifest.key != key {
                    return Err(refused(ProblemCode::KeyMismatch, manifest.key));
                }
                set_endpoint(key, base_url.trim_end_matches('/'), allow_private_network).await?;
                self.after_change(&[StoreId::global()]).await;
                Ok(())
            })
            .await;
        log_outcome(actor, "service_updated", (group.as_str(), key, None), None, &result).await;
        result
    }

    /// Turns service `key` on or off globally or for one store (store-scoped services).
    ///
    /// # Errors
    ///
    /// `not_found` for a service never approved; `action_not_allowed` for a store row of a global service.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
    pub async fn set_service_enabled(
        &self,
        key: &str,
        store: Option<&StoreId>,
        enabled: bool,
        actor: &Actor,
    ) -> LifecycleResult<()> {
        let group = ExtensionGroup::Plugins;
        let result = self
            .locked(group, key, async || {
                let record = service_record(key).await?;
                record.active().ok_or_else(|| refused(ProblemCode::NotFound, key))?;
                let row = find_service(key)
                    .await?
                    .ok_or_else(|| refused(ProblemCode::NotFound, key))?;
                let manifest = row
                    .manifest
                    .as_deref()
                    .and_then(|m| parse(m.as_bytes()).ok())
                    .map(|p| p.manifest)
                    .ok_or_else(|| refused(ProblemCode::InvalidManifest, key))?;
                if store.is_some() && manifest.store_scope == StoreScope::Global {
                    return Err(refused(
                        ProblemCode::ActionNotAllowed,
                        "the extension is not store-scoped",
                    ));
                }
                let target = store.cloned().unwrap_or_else(StoreId::global);
                set_flag(group, &manifest.code, key, &target, enabled).await?;
                self.after_change(&[target]).await;
                Ok(())
            })
            .await;
        let name = if enabled { "enabled" } else { "disabled" };
        log_outcome(actor, name, (group.as_str(), key, None), store, &result).await;
        result
    }

    /// Drops the manifest of service `key` waiting for approval; a service never approved is removed.
    ///
    /// # Errors
    ///
    /// `not_found`; `action_not_allowed` when nothing is pending.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
    pub async fn reject_service(&self, key: &str, actor: &Actor) -> LifecycleResult<()> {
        let group = ExtensionGroup::Plugins;
        let result = self
            .locked(group, key, async || {
                let record = service_record(key).await?;
                record
                    .pending()
                    .ok_or_else(|| refused(ProblemCode::ActionNotAllowed, "nothing is pending"))?;
                db::transaction(async |_tx| {
                    clear_pending(group, key).await?;
                    if record.active_version.is_none() {
                        delete_service(key).await?;
                    } else {
                        clear_pending_manifest(key).await?;
                    }
                    Ok(())
                })
                .await?;
                Ok(())
            })
            .await;
        log_outcome(actor, "discarded", (group.as_str(), key, None), None, &result).await;
        result
    }

    /// Removes service `key`: its record, flags, data version, row and shared key; `<Key>_<param>` settings and
    /// the log stay.
    ///
    /// # Errors
    ///
    /// `not_found`.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
    pub async fn remove_service(&self, key: &str, actor: &Actor) -> LifecycleResult<()> {
        let group = ExtensionGroup::Plugins;
        let result = self
            .locked(group, key, async || {
                let record = service_record(key).await?;
                announce_changing(ExtensionChanging {
                    group: group.as_str().to_string(),
                    key: key.to_string(),
                    action: "uninstall".to_string(),
                    from_version: record.active_version.clone(),
                    to_version: None,
                })
                .await;
                let stores = db::transaction(async |_tx| {
                    let stores = delete_managed(group, key).await?;
                    delete_service(key).await?;
                    Ok(stores)
                })
                .await?;
                let mut stores: Vec<StoreId> = stores.iter().filter_map(|s| StoreId::parse(s).ok()).collect();
                stores.push(StoreId::global());
                self.after_change(&stores).await;
                announce_changed(ExtensionChanged {
                    group: group.as_str().to_string(),
                    key: key.to_string(),
                    action: "uninstall".to_string(),
                    from_version: record.active_version.clone(),
                    to_version: None,
                })
                .await;
                Ok(())
            })
            .await;
        log_outcome(actor, "uninstalled", (group.as_str(), key, None), None, &result).await;
        result
    }
}

/// Stores `manifest` (served as `text`) waiting for approval at `endpoint` (base URL, private network), with
/// the sealed shared key when given, in one transaction; returns its approval hash.
async fn save_pending_manifest(
    manifest: &Manifest,
    text: &str,
    endpoint: (&str, bool),
    sealed_secret: Option<&str>,
) -> LifecycleResult<String> {
    let hash = approval_hash(manifest);
    db::transaction(async |_tx| {
        save_pending(&PendingVersion {
            group: ExtensionGroup::Plugins,
            key: manifest.key.clone(),
            tier: Tier::Service,
            version: manifest.version.clone(),
            checksum: sha256_hex(text.as_bytes()),
            key_id: SERVICE_KEY_ID.to_string(),
            permissions: manifest.permissions.clone(),
            permissions_hash: hash.clone(),
        })
        .await?;
        save_pending_service(&ServiceEndpointInput {
            key: &manifest.key,
            base_url: endpoint.0,
            allow_private_network: endpoint.1,
            pending_manifest: text,
        })
        .await?;
        if let Some(sealed) = sealed_secret {
            save_secret(&manifest.key, sealed).await?;
        }
        Ok(())
    })
    .await?;
    Ok(hash)
}

/// The record of service `key`.
async fn service_record(key: &str) -> LifecycleResult<ExtensionRecord> {
    find_record(ExtensionGroup::Plugins, key)
        .await?
        .filter(|r| r.tier() == Some(Tier::Service))
        .ok_or_else(|| refused(ProblemCode::NotFound, key))
}
