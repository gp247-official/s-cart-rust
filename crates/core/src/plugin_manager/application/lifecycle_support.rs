//! Types and file helpers of the extension lifecycle: the error and result of an operation, where a package
//! comes from, what staging produced, and the blocking file work the service runs off the async workers.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-PLG-001
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;

use super::intake::IntakeError;
use super::kinds::{ExtensionKind, KindError, version_dir};
use super::records::{Actor, LogEntry, installed_version, write_log};
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::manifest::{MAX_MANIFEST_BYTES, Manifest, parse};
use crate::plugin_manager::domain::package_paths::MANIFEST_FILE;
use crate::plugin_manager::domain::presence::{Action, Presence, allowed};
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::plugin_manager::domain::version::Version;

/// Staging directories older than this are leftovers of interrupted operations.
const STAGING_LEFTOVER_AGE: Duration = Duration::from_secs(3600);

/// Why an operation did not happen.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, thiserror::Error)]
pub enum LifecycleError {
    /// Refused: the problems say why; nothing changed.
    #[error("refused: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Refused(Vec<PackageProblem>),
    /// Infrastructure failure (database, file system, cache).
    #[error("{0}")]
    Failed(laravel::Error),
}

impl From<laravel::Error> for LifecycleError {
    fn from(error: laravel::Error) -> Self {
        Self::Failed(error)
    }
}

impl From<std::io::Error> for LifecycleError {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(error.into())
    }
}

impl LifecycleError {
    /// A refusal with one problem.
    pub fn refused(code: ProblemCode, detail: impl Into<String>) -> Self {
        Self::Refused(vec![PackageProblem::new(code, detail)])
    }

    /// Code of the first problem (`None` for a failure).
    pub fn code(&self) -> Option<ProblemCode> {
        match self {
            Self::Refused(problems) => problems.first().map(|p| p.code),
            Self::Failed(_) => None,
        }
    }
}

impl From<PackageProblem> for LifecycleError {
    fn from(problem: PackageProblem) -> Self {
        Self::Refused(vec![problem])
    }
}

impl From<KindError> for LifecycleError {
    fn from(error: KindError) -> Self {
        match error {
            KindError::Refused(problem) => problem.into(),
            KindError::Io(error) => Self::Failed(error.into()),
        }
    }
}

impl From<IntakeError> for LifecycleError {
    fn from(error: IntakeError) -> Self {
        match error {
            IntakeError::Refused(problems) => Self::Refused(problems),
            IntakeError::Io(error) => Self::Failed(error.into()),
        }
    }
}

/// Result of a lifecycle operation.
pub type LifecycleResult<T> = Result<T, LifecycleError>;

/// Where a package comes from.
///
/// AI-DLC: unit plugin-manager · story US-PLG-001
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageSource {
    /// An uploaded or local `.zip`.
    Zip(PathBuf),
    /// A package directory.
    Directory(PathBuf),
}

/// State of a staged package.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StagedStatus {
    /// Same permissions as the running version: it runs now.
    Activated,
    /// Waits for an administrator to approve its permissions.
    PendingApproval,
}

/// A staged package.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Staged {
    /// Group.
    pub group: ExtensionGroup,
    /// Key.
    pub key: String,
    /// Version.
    pub version: String,
    /// What happens next.
    pub status: StagedStatus,
    /// Declared permissions (names).
    pub permissions: Vec<String>,
    /// Declared external origins.
    pub origins: Vec<String>,
    /// Hash to send back when approving.
    pub permissions_hash: String,
    /// Manifest warnings (unknown keys…).
    pub warnings: Vec<String>,
}

/// Runs blocking file work off the async workers.
pub(super) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> LifecycleResult<T> {
    laravel::task::spawn_blocking(work)
        .await
        .map_err(|error| LifecycleError::Failed(laravel::Error::from(error)))
}

/// Store ids of flag rows.
pub(super) fn stores_of(stores: &[String]) -> Vec<StoreId> {
    let mut ids: Vec<StoreId> = stores.iter().filter_map(|s| StoreId::parse(s).ok()).collect();
    if !ids.iter().any(|s| s.as_str() == StoreId::GLOBAL) {
        ids.push(StoreId::global());
    }
    ids
}

/// `gp247.json` of a staged package, at most the allowed size.
pub(super) fn read_manifest_bytes(root: &Path) -> LifecycleResult<Vec<u8>> {
    let path = root.join(MANIFEST_FILE);
    let size = fs::metadata(&path).map_err(|e| LifecycleError::Failed(e.into()))?.len();
    if size > MAX_MANIFEST_BYTES as u64 {
        return Err(LifecycleError::refused(
            ProblemCode::InvalidManifest,
            "gp247.json is too large",
        ));
    }
    fs::read(&path).map_err(|e| LifecycleError::Failed(e.into()))
}

/// The manifest of an installed version.
pub(super) async fn read_manifest(storage: &Path, key: &str, version: &Version) -> LifecycleResult<Manifest> {
    let dir = version_dir(storage, key, version).ok_or_else(|| LifecycleError::refused(ProblemCode::NotFound, key))?;
    let bytes = blocking(move || read_manifest_bytes(&dir)).await??;
    parse(&bytes).map(|p| p.manifest).map_err(LifecycleError::Refused)
}

/// Versions of `key` on disk for `kind`.
pub(super) async fn versions_on_disk(kind: &dyn ExtensionKind, key: &str) -> LifecycleResult<Vec<Version>> {
    let storage = kind.storage().to_path_buf();
    let key = key.to_string();
    let found = blocking(move || super::kinds::scan_storage(&storage)).await?;
    Ok(found.into_iter().filter(|v| v.key == key).map(|v| v.version).collect())
}

/// Removes `versions` of `key`; failures are logged (the state change is already committed).
pub(super) async fn remove_versions(kind: &Arc<dyn ExtensionKind>, key: &str, versions: Vec<Version>) {
    if versions.is_empty() {
        return;
    }
    let kind = Arc::clone(kind);
    let key = key.to_string();
    let result = blocking(move || {
        for version in versions {
            if let Err(error) = kind.remove_version(&key, &version) {
                tracing::warn!(%error, extension = %key, version = %version, "old extension version left on disk");
            }
        }
    })
    .await;
    if let Err(error) = result {
        tracing::warn!(%error, "removing old extension versions failed");
    }
}

/// Counts (and with `remove`, deletes) staging directories older than one hour.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn leftover_staging(root: &Path, remove: bool) -> usize {
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut count = 0;
    for entry in entries.filter_map(Result::ok) {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|modified| now.duration_since(modified).unwrap_or_default() > STAGING_LEFTOVER_AGE);
        if !old {
            continue;
        }
        count += 1;
        if remove && let Err(error) = fs::remove_dir_all(entry.path()) {
            tracing::warn!(%error, "staging leftover could not be removed");
        }
    }
    count
}

/// Writes the log entry of `result`.
pub(super) async fn log_outcome<T>(
    actor: &Actor,
    action: &str,
    target: (&str, &str, Option<&str>),
    store: Option<&StoreId>,
    result: &LifecycleResult<T>,
) {
    let (group, key, version) = target;
    let (outcome, code, detail) = match result {
        Ok(_) => ("ok", None, None),
        Err(LifecycleError::Refused(problems)) => (
            "rejected",
            problems.first().map(|p| p.code.as_str()),
            Some(
                json!(
                    problems
                        .iter()
                        .map(|p| json!({"code": p.code.as_str(), "detail": p.detail}))
                        .collect::<Vec<_>>()
                )
                .to_string(),
            ),
        ),
        Err(LifecycleError::Failed(error)) => {
            tracing::error!(%error, action, key, "extension operation failed");
            ("failed", None, None)
        }
    };
    let action = if outcome == "rejected" { "rejected" } else { action };
    write_log(
        actor,
        LogEntry {
            action,
            group,
            key,
            version,
            store,
            outcome,
            code,
            detail,
        },
    )
    .await;
}

/// Whether `action` applies to `(group, key)` in presence `state` (`has_pending`: a version awaits approval).
///
/// # Errors
///
/// The presence refusal; `orphan_source_missing` carries the way out (see [`orphan_notice`]).
pub(super) async fn check_presence(
    group: ExtensionGroup,
    key: &str,
    kind: &dyn ExtensionKind,
    (state, action, has_pending): (Presence, Action, bool),
) -> LifecycleResult<()> {
    match allowed(state, action, has_pending) {
        Ok(()) => Ok(()),
        Err(ProblemCode::OrphanSourceMissing) => Err(LifecycleError::refused(
            ProblemCode::OrphanSourceMissing,
            orphan_notice(group, key, kind.storage()).await,
        )),
        Err(code) => Err(LifecycleError::refused(code, key)),
    }
}

/// What an operator does about an orphan: the data version it was registered with, the folder to copy back
/// from the original site, or the command that forgets it. The folder is shown on purpose — only
/// administrators and operators see it, and they need it to restore the files.
///
/// AI-DLC: unit plugin-manager · story US-PLG-orphan-source-missing-notice
pub async fn orphan_notice(group: ExtensionGroup, key: &str, storage: &Path) -> String {
    let version = match installed_version(key).await {
        Ok(version) => version,
        Err(error) => {
            tracing::warn!(%error, extension = %key, "data version of an orphan could not be read");
            None
        }
    };
    let shown = version.as_deref().unwrap_or("?");
    format!(
        "{key} (data version {shown}): copy the folder {} back from the original site (same version), or run          gp247:ext-forget {} {key}",
        storage.join(key).join(shown).display(),
        group.slug()
    )
}
