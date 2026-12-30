//! How a package enters the lifecycle service: intake, signature and checksums, manifest, tier checks, then its
//! version directory and the pending record; it runs at once when it asks for no new permission. Every refusal
//! happens before any side effect, and a failure later on leaves nothing that would block another try.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-001
// @aidlc-story US-PLG-005
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer
// @aidlc-adr ADR-plugin-manager-marketplace-publisher-identity

use super::intake::{Staging, stage_directory, stage_zip};
use super::kinds::{ExtensionKind, version_dir};
use super::lifecycle::ExtensionLifecycle;
use super::lifecycle_online::Expected;
use super::lifecycle_support::{LifecycleError, LifecycleResult, PackageSource, Staged, StagedStatus};
use super::lifecycle_support::{
    blocking, check_presence, log_outcome, read_manifest_bytes, remove_versions, versions_on_disk,
};
use super::ownership::check_ownership;
use super::records::{Actor, ExtensionRecord, PendingVersion, clear_pending, find_record, save_pending};
use super::trusted_keys::{TrustedKeySet, load_trusted_keys};
use super::verifier::{VerifiedPackage, sha256_hex, verify};
use crate::plugin_manager::domain::errors::ProblemCode;
use crate::plugin_manager::domain::manifest::{Manifest, parse};
use crate::plugin_manager::domain::package_paths::MANIFEST_FILE;
use crate::plugin_manager::domain::presence::{Action, check_new_version, presence};
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::plugin_manager::domain::version::{Version, core_in_ranges};
use std::sync::Arc;

/// A package checked in staging, before it touches the store.
struct Prepared {
    staging: Staging,
    verified: VerifiedPackage,
    manifest: Manifest,
    warnings: Vec<String>,
    kind: Arc<dyn ExtensionKind>,
}

impl ExtensionLifecycle {
    /// Stages a package: checks it completely, stores its version directory and records it as pending; when the
    /// extension already runs with the same permissions, the new version runs at once.
    ///
    /// # Errors
    ///
    /// [`LifecycleError::Refused`] with the problems found (nothing is kept); [`LifecycleError::Failed`].
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-001
    pub async fn stage(&self, source: PackageSource, actor: &Actor) -> LifecycleResult<Staged> {
        self.stage_expecting(source, None, actor).await
    }

    /// [`Self::stage`], for a package that must also be what `expected` says (a marketplace download).
    pub(super) async fn stage_expecting(
        &self,
        source: PackageSource,
        expected: Option<&Expected>,
        actor: &Actor,
    ) -> LifecycleResult<Staged> {
        let prepared = self.prepare(source, expected).await;
        let target = prepared
            .as_ref()
            .map(|p| {
                (
                    p.manifest.group.as_str(),
                    p.manifest.key.clone(),
                    Some(p.manifest.version.as_str().to_string()),
                )
            })
            .unwrap_or(("", String::new(), None));
        let result = match prepared {
            Ok(prepared) => self.record_staged(prepared, actor, true).await,
            Err(error) => Err(error),
        };
        let action = if matches!(&result, Ok(s) if s.status == StagedStatus::Activated) {
            "activated"
        } else {
            "staged"
        };
        log_outcome(actor, action, (target.0, &target.1, target.2.as_deref()), None, &result).await;
        result
    }

    /// Records a version found on disk without a record (`local_only`) as pending, after the same checks as an
    /// upload (the package must be signed).
    ///
    /// # Errors
    ///
    /// As [`Self::stage`]; `not_found` when the version is not on disk.
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-local-install-publishes-assets
    pub async fn adopt_local(
        &self,
        group: ExtensionGroup,
        key: &str,
        version: &str,
        actor: &Actor,
    ) -> LifecycleResult<Staged> {
        let result = async {
            let version =
                Version::parse(version).ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, version))?;
            let dir = self
                .active()
                .kinds()
                .of_group(group)
                .find_map(|kind| version_dir(kind.storage(), key, &version).filter(|d| d.join(MANIFEST_FILE).is_file()))
                .ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, key))?;
            let prepared = self.prepare(PackageSource::Directory(dir), None).await?;
            if prepared.manifest.key != key || prepared.manifest.group != group || prepared.manifest.version != version
            {
                return Err(LifecycleError::refused(ProblemCode::KeyMismatch, key));
            }
            self.record_staged(prepared, actor, false).await
        }
        .await;
        log_outcome(actor, "staged", (group.as_str(), key, Some(version)), None, &result).await;
        result
    }

    /// Intake, signature, manifest and tier checks; what a download promised is checked as soon as it is known.
    async fn prepare(&self, source: PackageSource, expected: Option<&Expected>) -> LifecycleResult<Prepared> {
        let staging_root = self.config().staging_dir();
        let staging = blocking(move || match source {
            PackageSource::Zip(path) => stage_zip(&path, &staging_root),
            PackageSource::Directory(path) => stage_directory(&path, &staging_root),
        })
        .await??;
        let keys: TrustedKeySet = load_trusted_keys().await?;
        let marketplace_keys = keys.clone();
        let root = staging.path().to_path_buf();
        let verified = blocking(move || verify(&root, &keys))
            .await?
            .map_err(|error| match error {
                Ok(problems) => LifecycleError::Refused(problems),
                Err(io) => LifecycleError::Failed(io.into()),
            })?;
        if expected.is_some() && !marketplace_keys.is_marketplace_key(&verified.key_id) {
            // WHY: a key trusted for uploads must not vouch for what the marketplace's server sends.
            return Err(LifecycleError::refused(
                ProblemCode::SignatureUntrusted,
                verified.key_id.as_str(),
            ));
        }
        let bytes = read_manifest_bytes(staging.path())?;
        let parsed = parse(&bytes).map_err(LifecycleError::Refused)?;
        let manifest = parsed.manifest;
        if expected.is_some_and(|e| e.group != manifest.group || e.key != manifest.key) {
            return Err(LifecycleError::refused(ProblemCode::KeyMismatch, manifest.key.as_str()));
        }
        let kind = self
            .active()
            .kinds()
            .get(manifest.group, manifest.tier)
            .cloned()
            .ok_or_else(|| LifecycleError::refused(ProblemCode::TypeMismatch, manifest.tier.as_str()))?;
        self.check_requirements(&manifest).await?;
        kind.check(staging.path(), &manifest)
            .await
            .map_err(LifecycleError::Refused)?;
        Ok(Prepared {
            staging,
            verified,
            manifest,
            warnings: parsed.warnings,
            kind,
        })
    }

    /// `requireCore` and `requireGp247Extensions`.
    async fn check_requirements(&self, manifest: &Manifest) -> LifecycleResult<()> {
        if !core_in_ranges(&manifest.require_core, self.core_version()) {
            return Err(LifecycleError::refused(
                ProblemCode::NotCompatible,
                format!("requireCore {}", manifest.require_core.join(", ")),
            ));
        }
        if manifest.require_extensions.is_empty() {
            return Ok(());
        }
        let snapshot = self.active().current().await;
        let missing: Vec<&String> = manifest
            .require_extensions
            .iter()
            .filter(|required| !snapshot.all().iter().any(|e| &e.key == *required && e.enabled_globally))
            .collect();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(LifecycleError::refused(
                ProblemCode::NotCompatible,
                format!(
                    "requireGp247Extensions {}",
                    missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                ),
            ))
        }
    }

    /// Under the lock: presence checks, version directory, pending record, immediate activation when allowed.
    async fn record_staged(&self, prepared: Prepared, actor: &Actor, store_files: bool) -> LifecycleResult<Staged> {
        let manifest = &prepared.manifest;
        let key = manifest.key.clone();
        self.locked(manifest.group, &key, async || {
            let record = find_record(manifest.group, &key).await?;
            let on_disk = versions_on_disk(prepared.kind.as_ref(), &key).await?;
            let state = presence(record.as_ref().map(ExtensionRecord::view).as_ref(), &on_disk);
            check_presence(
                manifest.group,
                &key,
                prepared.kind.as_ref(),
                (state, Action::Install, false),
            )
            .await?;
            let active = record.as_ref().and_then(ExtensionRecord::active);
            // WHY: a version left behind by a rollback is neither running nor waiting; the package just checked takes its
            // place, else that version could never be installed again.
            let left_behind = store_files
                && record.is_some()
                && on_disk.contains(&manifest.version)
                && active.as_ref() != Some(&manifest.version)
                && record.as_ref().and_then(ExtensionRecord::pending).as_ref() != Some(&manifest.version);
            let others: Vec<Version> = if store_files && !left_behind {
                on_disk.clone()
            } else {
                on_disk.iter().filter(|v| **v != manifest.version).cloned().collect()
            };
            check_new_version(
                &manifest.version,
                active.as_ref(),
                &others,
                manifest.min_update_from.as_ref(),
            )
            .map_err(|code| LifecycleError::refused(code, manifest.version.as_str()))?;
            if self.is_bundled(manifest.group, &manifest.key) {
                return Err(LifecycleError::refused(ProblemCode::KeyReserved, manifest.key.as_str()));
            }
            check_ownership(manifest).await?;
            let running_signer = record
                .as_ref()
                .filter(|r| r.active_version.is_some())
                .and_then(|r| r.key_id.as_deref());
            if let Some(signer) = running_signer
                && !load_trusted_keys()
                    .await?
                    .marketplace()
                    .same_publisher(signer, &prepared.verified.key_id)
            {
                // WHY: a second trusted publisher must not replace another publisher's extension.
                return Err(LifecycleError::refused(
                    ProblemCode::SignerChanged,
                    prepared.verified.key_id.as_str(),
                ));
            }
            let old_pending = record
                .as_ref()
                .and_then(ExtensionRecord::pending)
                .filter(|p| *p != manifest.version);
            if left_behind {
                remove_versions(&prepared.kind, &key, vec![manifest.version.clone()]).await;
            }
            if store_files {
                let kind = Arc::clone(&prepared.kind);
                let (staging, key_owned, version) = (
                    prepared.staging.path().to_path_buf(),
                    key.clone(),
                    manifest.version.clone(),
                );
                blocking(move || kind.store_version(&staging, &key_owned, &version)).await??;
            }
            let hash = sha256_hex(manifest.permissions.canonical().as_bytes());
            let saved = save_pending(&PendingVersion {
                group: manifest.group,
                key: key.clone(),
                tier: manifest.tier,
                version: manifest.version.clone(),
                checksum: prepared.verified.checksum.clone(),
                key_id: prepared.verified.key_id.clone(),
                permissions: manifest.permissions.clone(),
                permissions_hash: hash.clone(),
            })
            .await;
            if let Err(error) = saved {
                // WHY: files nobody recorded would refuse every later try as `already_installed`.
                if store_files {
                    remove_versions(&prepared.kind, &key, vec![manifest.version.clone()]).await;
                }
                return Err(error.into());
            }
            if let Some(old) = old_pending {
                remove_versions(&prepared.kind, &key, vec![old]).await;
            }
            let same_permissions = record
                .as_ref()
                .is_some_and(|r| active.is_some() && r.permissions_hash.as_deref() == Some(hash.as_str()));
            let status = if same_permissions {
                if let Err(error) = self.activate(manifest.group, &key, actor, "update").await {
                    // WHY: left waiting, the version would refuse every later try as `already_installed`.
                    if let Err(error) = clear_pending(manifest.group, &key).await {
                        tracing::error!(%error, extension = %key, "a version that could not run is still recorded");
                    }
                    if store_files {
                        remove_versions(&prepared.kind, &key, vec![manifest.version.clone()]).await;
                    }
                    return Err(error);
                }
                StagedStatus::Activated
            } else {
                StagedStatus::PendingApproval
            };
            Ok(Staged {
                group: manifest.group,
                key: key.clone(),
                version: manifest.version.as_str().to_string(),
                status,
                permissions: manifest.permissions.names().to_vec(),
                origins: manifest.permissions.origins().to_vec(),
                permissions_hash: hash,
                warnings: prepared.warnings.clone(),
            })
        })
        .await
    }
}
