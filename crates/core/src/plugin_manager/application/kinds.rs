//! Extension kinds: each tier installable from a package (P0 templates from `gp247-front`, P1 declarative plugins
//! from the core) registers one [`ExtensionKind`]; the core owns the pipeline and asks the kind only to check a
//! staged package, store a version, list what is on disk and remove a version.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-extension-tier-model
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer

use std::fmt;
use std::fs;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use laravel::config::Config;

use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::manifest::{Manifest, valid_key};
use crate::plugin_manager::domain::package_paths::MANIFEST_FILE;
use crate::plugin_manager::domain::presence::Action;
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use crate::plugin_manager::domain::version::Version;

/// Boxed future returned by kinds (the trait is used as `dyn`).
pub type KindFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// One version of an extension found on disk.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnDiskVersion {
    /// Extension key (directory name).
    pub key: String,
    /// Version (directory name).
    pub version: Version,
    /// Version directory.
    pub path: PathBuf,
}

/// A tier installable from a package.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub trait ExtensionKind: Send + Sync + 'static {
    /// `configGroup` of the packages of this kind.
    fn group(&self) -> ExtensionGroup;

    /// Tier of the packages of this kind.
    fn tier(&self) -> Tier;

    /// Version store: `<storage>/<Key>/<version>/`.
    fn storage(&self) -> &Path;

    /// Tier-specific checks of the staged package (files allowed, templates compile, permissions declared).
    ///
    /// # Errors
    ///
    /// Every problem found.
    fn check<'a>(
        &'a self,
        staging: &'a Path,
        manifest: &'a Manifest,
    ) -> KindFuture<'a, Result<(), Vec<PackageProblem>>>;

    /// Why `action` cannot run on `key` now (`template_in_use`, `extension_protected`), `None` when it can.
    fn block_reason<'a>(&'a self, key: &'a str, action: Action) -> KindFuture<'a, Option<PackageProblem>> {
        let _ = (key, action);
        Box::pin(async { None })
    }

    /// Moves the staged package to its immutable version directory; returns that directory.
    ///
    /// # Errors
    ///
    /// `already_installed` when the directory exists; I/O failures.
    fn store_version(&self, staging: &Path, key: &str, version: &Version) -> Result<PathBuf, KindError> {
        store_version_in(self.storage(), staging, key, version)
    }

    /// Versions on disk (directories holding a `gp247.json`), sorted by key then version.
    fn scan(&self) -> Vec<OnDiskVersion> {
        scan_storage(self.storage())
    }

    /// Removes one version directory.
    ///
    /// # Errors
    ///
    /// I/O failures (a missing directory is not an error).
    fn remove_version(&self, key: &str, version: &Version) -> Result<(), KindError> {
        remove_version_in(self.storage(), key, version)
    }
}

/// Why a kind could not store or remove a version.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, thiserror::Error)]
pub enum KindError {
    /// The operation was refused.
    #[error("{0}")]
    Refused(PackageProblem),
    /// File system failure.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Directory of `key` at `version` in `storage`, `None` for a key that is not a plain identifier.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn version_dir(storage: &Path, key: &str, version: &Version) -> Option<PathBuf> {
    valid_key(key).then(|| storage.join(key).join(version.as_str()))
}

/// Default [`ExtensionKind::store_version`]: renames the staging directory into place (copies across file systems).
///
/// # Errors
///
/// As [`ExtensionKind::store_version`].
pub fn store_version_in(storage: &Path, staging: &Path, key: &str, version: &Version) -> Result<PathBuf, KindError> {
    let target = version_dir(storage, key, version)
        .ok_or_else(|| KindError::Refused(PackageProblem::new(ProblemCode::InvalidManifest, "configKey")))?;
    if target.exists() {
        return Err(KindError::Refused(PackageProblem::new(
            ProblemCode::AlreadyInstalled,
            version.as_str(),
        )));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(staging, &target).is_err() {
        // WHY: staging and the store may sit on different volumes; copy then let the staging guard clean up.
        copy_tree(staging, &target).inspect_err(|_| {
            let _ = fs::remove_dir_all(&target);
        })?;
    }
    Ok(target)
}

/// Copies the regular files and directories of `source` into the new directory `target`.
fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let kind = fs::symlink_metadata(entry.path())?.file_type();
        let to = target.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &to)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// Default [`ExtensionKind::scan`].
pub fn scan_storage(storage: &Path) -> Vec<OnDiskVersion> {
    let mut found = Vec::new();
    for key_dir in read_dirs(storage) {
        let Some(key) = key_dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|k| valid_key(k))
            .map(str::to_string)
        else {
            continue;
        };
        for version_dir in read_dirs(&key_dir) {
            let Some(version) = version_dir
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(Version::parse)
            else {
                continue;
            };
            if version_dir.join(MANIFEST_FILE).is_file() {
                found.push(OnDiskVersion {
                    key: key.clone(),
                    version,
                    path: version_dir,
                });
            }
        }
    }
    found.sort_by(|a, b| a.key.cmp(&b.key).then_with(|| a.version.cmp(&b.version)));
    found
}

/// Sub-directories of `dir` (not following links); empty when unreadable.
fn read_dirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir()))
        .map(|e| e.path())
        .collect()
}

/// Default [`ExtensionKind::remove_version`].
///
/// # Errors
///
/// As [`ExtensionKind::remove_version`].
pub fn remove_version_in(storage: &Path, key: &str, version: &Version) -> Result<(), KindError> {
    let Some(dir) = version_dir(storage, key, version) else {
        return Ok(());
    };
    match fs::remove_dir_all(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let key_dir = storage.join(key);
    if fs::read_dir(&key_dir).is_ok_and(|mut entries| entries.next().is_none()) {
        let _ = fs::remove_dir(&key_dir);
    }
    Ok(())
}

/// The locked set of kinds, one per `(group, tier)`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Clone, Default)]
pub struct ExtensionKinds {
    kinds: Vec<Arc<dyn ExtensionKind>>,
}

impl fmt::Debug for ExtensionKinds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.kinds.iter().map(|k| (k.group(), k.tier())))
            .finish()
    }
}

impl ExtensionKinds {
    /// Locks `kinds`.
    ///
    /// # Errors
    ///
    /// One message per `(group, tier)` registered twice, or per kind whose tier is not installed from packages.
    pub fn new(kinds: Vec<Arc<dyn ExtensionKind>>) -> Result<Self, Vec<String>> {
        let mut errors = Vec::new();
        for (index, kind) in kinds.iter().enumerate() {
            if !kind.tier().installs_from_package() || kind.tier().group() != kind.group() {
                errors.push(format!(
                    "extension kind {:?}/{:?} cannot install packages",
                    kind.group(),
                    kind.tier()
                ));
            }
            if kinds[..index]
                .iter()
                .any(|k| k.group() == kind.group() && k.tier() == kind.tier())
            {
                errors.push(format!(
                    "extension kind {:?}/{:?} is registered twice",
                    kind.group(),
                    kind.tier()
                ));
            }
        }
        if errors.is_empty() {
            Ok(Self { kinds })
        } else {
            Err(errors)
        }
    }

    /// The kind for `group` and `tier`.
    pub fn get(&self, group: ExtensionGroup, tier: Tier) -> Option<&Arc<dyn ExtensionKind>> {
        self.kinds.iter().find(|k| k.group() == group && k.tier() == tier)
    }

    /// The kinds of `group`.
    pub fn of_group(&self, group: ExtensionGroup) -> impl Iterator<Item = &Arc<dyn ExtensionKind>> {
        self.kinds.iter().filter(move |k| k.group() == group)
    }

    /// Every kind.
    pub fn all(&self) -> &[Arc<dyn ExtensionKind>] {
        &self.kinds
    }
}

/// Kinds declared so far, kept in the application's configuration until the core locks them.
#[derive(Clone, Default)]
struct DeclaredKinds(Vec<Arc<dyn ExtensionKind>>);

/// Declares `kind` from a provider's `config` hook; the core locks every kind in `register`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn declare_kind(config: &mut Config, kind: Arc<dyn ExtensionKind>) {
    if config.get::<DeclaredKinds>().is_none() {
        config.set(DeclaredKinds::default());
    }
    if let Some(declared) = config.get_mut::<DeclaredKinds>() {
        declared.0.push(kind);
    }
}

/// Locks the kinds declared in `config`.
///
/// # Errors
///
/// As [`ExtensionKinds::new`].
pub fn lock_kinds(config: &Config) -> Result<ExtensionKinds, Vec<String>> {
    ExtensionKinds::new(config.get::<DeclaredKinds>().map(|d| d.0.clone()).unwrap_or_default())
}
