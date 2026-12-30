//! What is running: a snapshot of every extension with an active version, its checked manifest read from disk and
//! its enabled state per store. Memoized per process and refreshed when the `extensions` cache version moves
//! (≤ 1 s); the read path never writes. A broken source (missing directory, unreadable manifest) makes the
//! extension inactive — fail-closed — and is logged, never repaired on the read path.
//!
//! B5b: bundled plugins (P4) join from the declarations compiled into the binary, external services (P2) from
//! their approved manifest while their circuit is closed (ADR-plugin-manager-bundled-plugin-toggle,
//! ADR-plugin-manager-service-registration-and-health).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces
// @aidlc-adr ADR-plugin-manager-extension-tier-model
// @aidlc-adr ADR-plugin-manager-bundled-plugin-toggle

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::admin_shell::domain::registry::MenuItem;
use crate::compat_foundation::application::cache_version::{DEFAULT_CHECK_INTERVAL_MS, VersionedMemo, unavailable};
use crate::kernel::Locale;
use crate::kernel::error::DomainError;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::domain::manifest::{MAX_MANIFEST_BYTES, Manifest, StoreScope, parse};
use crate::plugin_manager::domain::package_paths::MANIFEST_FILE;
use crate::plugin_manager::domain::permissions::{EXTERNAL_ORIGINS, LANG, SCRIPTS};
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use crate::plugin_manager::domain::version::Version;

use super::bundled::{BundledPlugins, ShippedTemplate};
use super::kinds::{ExtensionKinds, version_dir};
use super::records::{EXTENSIONS_CACHE_GROUP, ExtensionRecord, all_flags, all_records};
use super::service_records::{ServiceRow, all_services};
use crate::plugin_manager::domain::circuit::Circuit;

/// Admin path prefix of the declarative plugin screens.
pub const PLUGIN_PATH_PREFIX: &str = "ext";

/// One extension with an active version whose source is intact.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveExtension {
    /// Group.
    pub group: ExtensionGroup,
    /// Key.
    pub key: String,
    /// Tier.
    pub tier: Tier,
    /// Version served.
    pub version: Version,
    /// Its directory.
    pub path: PathBuf,
    /// Its checked manifest.
    pub manifest: Arc<Manifest>,
    /// GLOBAL flag.
    pub enabled_globally: bool,
    /// Per-store flags.
    pub store_flags: BTreeMap<String, bool>,
}

impl ActiveExtension {
    /// Whether the extension runs for `store`: GLOBAL on, and the store's row not off when it is store-scoped.
    pub fn enabled_for(&self, store: &StoreId) -> bool {
        self.enabled_globally
            && (self.manifest.store_scope == StoreScope::Global
                || self.store_flags.get(store.as_str()).copied().unwrap_or(true))
    }
}

/// A storefront partial of a declarative plugin.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginPartial {
    /// Plugin key.
    pub key: String,
    /// `blocks` or `hooks`.
    pub kind: String,
    /// Block or hook name (file stem).
    pub name: String,
    /// File to render.
    pub path: PathBuf,
}

/// A language file of a declarative plugin or a template.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginLangFile {
    /// Key of the plugin or template.
    pub key: String,
    /// Language of its texts.
    pub locale: Locale,
    /// The file.
    pub path: PathBuf,
}

/// Script and origin needs of the extensions running for a store (input of the CSP).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CspNeeds {
    /// Some running extension ships browser scripts.
    pub scripts: bool,
    /// Approved external origins, sorted, without duplicates.
    pub origins: Vec<String>,
}

/// Snapshot of the running extensions.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActiveSnapshot {
    extensions: Vec<ActiveExtension>,
    bundled_menus: BTreeMap<String, Vec<MenuItem>>,
    services: BTreeMap<String, ServiceEndpoint>,
}

/// Where a running external service (P2) is reached.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceEndpoint {
    /// Base URL.
    pub base_url: String,
    /// The service may live on a private network.
    pub allow_private_network: bool,
}

impl ActiveSnapshot {
    /// A snapshot of `extensions`.
    pub fn new(mut extensions: Vec<ActiveExtension>) -> Self {
        extensions.sort_by(|a, b| (a.group, &a.key).cmp(&(b.group, &b.key)));
        Self {
            extensions,
            bundled_menus: BTreeMap::new(),
            services: BTreeMap::new(),
        }
    }

    /// The same snapshot with the admin menu items of bundled plugin `key`.
    #[must_use]
    pub fn with_bundled_menu(mut self, key: &str, items: Vec<MenuItem>) -> Self {
        self.bundled_menus.insert(key.to_string(), items);
        self
    }

    /// The same snapshot where service `key` is reached at `endpoint`.
    #[must_use]
    pub fn with_service(mut self, key: &str, endpoint: ServiceEndpoint) -> Self {
        self.services.insert(key.to_string(), endpoint);
        self
    }

    /// Where the running service `key` is reached.
    pub fn service(&self, key: &str) -> Option<&ServiceEndpoint> {
        self.get(ExtensionGroup::Plugins, key)
            .filter(|e| e.tier == Tier::Service)
            .and(self.services.get(key))
    }

    /// Running services of `store` that provide `capability` at one of `versions`.
    pub fn services_providing(&self, store: &StoreId, capability: &str, versions: &[u32]) -> Vec<&ActiveExtension> {
        self.enabled(store)
            .filter(|e| e.tier == Tier::Service && self.services.contains_key(&e.key))
            .filter(|e| {
                e.manifest
                    .capabilities
                    .iter()
                    .any(|c| c.name == capability && versions.contains(&c.version))
            })
            .collect()
    }

    /// Every running extension.
    pub fn all(&self) -> &[ActiveExtension] {
        &self.extensions
    }

    /// The extension `(group, key)` with an intact active version.
    pub fn get(&self, group: ExtensionGroup, key: &str) -> Option<&ActiveExtension> {
        self.extensions.iter().find(|e| e.group == group && e.key == key)
    }

    /// Whether `(group, key)` runs for `store`.
    pub fn is_enabled(&self, group: ExtensionGroup, key: &str, store: &StoreId) -> bool {
        self.get(group, key).is_some_and(|e| e.enabled_for(store))
    }

    /// Extensions running for `store`.
    pub fn enabled(&self, store: &StoreId) -> impl Iterator<Item = &ActiveExtension> {
        self.extensions.iter().filter(move |e| e.enabled_for(store))
    }

    /// The declarative plugin `key` when it runs for `store`.
    pub fn plugin(&self, key: &str, store: &StoreId) -> Option<&ActiveExtension> {
        self.get(ExtensionGroup::Plugins, key)
            .filter(|e| e.tier == Tier::Declarative && e.enabled_for(store))
    }

    /// Version and directory served for the template `key` (enabled globally).
    pub fn template(&self, key: &str) -> Option<&ActiveExtension> {
        self.get(ExtensionGroup::Templates, key).filter(|e| e.enabled_globally)
    }

    /// Admin menu items of the declarative and bundled plugins running for `store`.
    pub fn menu(&self, store: &StoreId) -> Vec<MenuItem> {
        let mut items: Vec<MenuItem> = self
            .enabled(store)
            .filter(|e| e.tier == Tier::Bundled)
            .filter_map(|e| self.bundled_menus.get(&e.key))
            .flatten()
            .cloned()
            .collect();
        for plugin in self.enabled(store).filter(|e| e.tier == Tier::Declarative) {
            for decl in &plugin.manifest.admin.menu {
                let path = format!("{PLUGIN_PATH_PREFIX}/{}/config", plugin.key);
                let mut item = MenuItem::link(format!("ext.{}.{}", plugin.key, decl.key), decl.label.clone(), path)
                    .order(i32::try_from(decl.order).unwrap_or(i32::MAX));
                if let Some(parent) = &decl.parent {
                    item = item.parent(parent.clone());
                }
                if let Some(icon) = &decl.icon {
                    item = item.icon(icon.clone());
                }
                items.push(item);
            }
        }
        items
    }

    /// Storefront partials of the declarative plugins running for `store`, by plugin key then file name.
    pub fn partials(&self, store: &StoreId) -> Vec<PluginPartial> {
        let mut partials = Vec::new();
        for plugin in self.enabled(store).filter(|e| e.tier == Tier::Declarative) {
            for kind in ["blocks", "hooks"] {
                let Ok(entries) = fs::read_dir(plugin.path.join("views").join(kind)) else {
                    continue;
                };
                for entry in entries.filter_map(Result::ok) {
                    let path = entry.path();
                    let Some(name) = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .and_then(|n| n.strip_suffix(".html"))
                        .map(str::to_string)
                    else {
                        continue;
                    };
                    partials.push(PluginPartial {
                        key: plugin.key.clone(),
                        kind: kind.to_string(),
                        name,
                        path,
                    });
                }
            }
        }
        partials.sort_by(|a, b| (&a.key, &a.kind, &a.name).cmp(&(&b.key, &b.kind, &b.name)));
        partials
    }

    /// Language files `lang/<locale>.json` of the declarative plugins and templates turned on, by key then locale. The
    /// switch of a store does not matter: texts are kept once for the site, and a store without the plugin never asks for
    /// them. A package whose manifest does not declare `lang` brings no texts, since nobody approved them.
    pub fn lang_files(&self) -> Vec<PluginLangFile> {
        let mut files = Vec::new();
        for plugin in self
            .extensions
            .iter()
            .filter(|e| matches!(e.tier, Tier::Declarative | Tier::Template) && e.enabled_globally)
            .filter(|e| e.manifest.permissions.contains(LANG))
        {
            let Ok(entries) = fs::read_dir(plugin.path.join("lang")) else {
                continue;
            };
            for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
                let code = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| n.strip_suffix(".json"));
                if let Some(locale) = code.and_then(|code| Locale::parse(code).ok()) {
                    files.push(PluginLangFile {
                        key: plugin.key.clone(),
                        locale,
                        path,
                    });
                }
            }
        }
        files.sort_by(|a, b| (&a.key, &a.locale).cmp(&(&b.key, &b.locale)));
        files
    }

    /// What the CSP of `store` must allow for the running extensions.
    pub fn csp(&self, store: &StoreId) -> CspNeeds {
        let mut needs = CspNeeds::default();
        for extension in self.enabled(store) {
            let permissions = &extension.manifest.permissions;
            needs.scripts |= permissions.contains(SCRIPTS);
            if permissions.contains(EXTERNAL_ORIGINS) {
                needs.origins.extend(permissions.origins().iter().cloned());
            }
        }
        needs.origins.sort();
        needs.origins.dedup();
        needs
    }
}

/// Builds the snapshot from the records, the flags and the manifests on disk (blocking file reads).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn build_snapshot(
    kinds: &ExtensionKinds,
    records: &[ExtensionRecord],
    flags: &[(String, String, String, bool)],
) -> ActiveSnapshot {
    let sources = SnapshotSources {
        kinds,
        bundled: &BundledPlugins::default(),
        services: &[],
    };
    build_full_snapshot(&sources, records, flags)
}

/// What the snapshot is built from besides the records and the flags.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
pub struct SnapshotSources<'a> {
    /// Installable kinds (P0 / P1).
    pub kinds: &'a ExtensionKinds,
    /// Bundled plugins compiled into the binary (P4).
    pub bundled: &'a BundledPlugins,
    /// Service rows (P2).
    pub services: &'a [ServiceRow],
}

/// Keys of the installed packages whose key a plugin of this build has too.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
pub fn packages_replaced(bundled: &BundledPlugins, records: &[ExtensionRecord]) -> BTreeSet<String> {
    let brought: BTreeSet<&str> = bundled
        .all()
        .iter()
        .filter_map(|plugin| plugin.manifest())
        .map(|manifest| manifest.key.as_str())
        .collect();
    records
        .iter()
        .filter(|record| record.group == ExtensionGroup::Plugins.as_str() && brought.contains(record.key.as_str()))
        .map(|record| record.key.clone())
        .collect()
}

/// `(enabled globally, per-store flags)` of `(group, key)`.
fn flags_of(
    flags: &[(String, String, String, bool)],
    group: ExtensionGroup,
    key: &str,
) -> (bool, BTreeMap<String, bool>) {
    let mut enabled_globally = false;
    let mut store_flags = BTreeMap::new();
    for (_, _, store, enabled) in flags.iter().filter(|(g, k, _, _)| g == group.as_str() && *k == key) {
        if store == StoreId::GLOBAL {
            enabled_globally = *enabled;
        } else {
            store_flags.insert(store.clone(), *enabled);
        }
    }
    (enabled_globally, store_flags)
}

/// Builds the snapshot of every tier: P0 / P1 from their records and directories, P4 from the declarations, P2
/// from the approved manifests of services whose circuit is closed (blocking file reads).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
pub fn build_full_snapshot(
    sources: &SnapshotSources<'_>,
    records: &[ExtensionRecord],
    flags: &[(String, String, String, bool)],
) -> ActiveSnapshot {
    let mut snapshot = ActiveSnapshot::default();
    for key in flags_without_source(sources.bundled, records, flags) {
        tracing::warn!(plugin = %key, "a plugin is turned on but this build does not contain it; not served");
    }
    // WHY the compiled one wins: a later version of the product may bring a plugin whose key a package already took, and two
    // extensions sharing one key would share their switch and settings.
    let replaced = packages_replaced(sources.bundled, records);
    for key in &replaced {
        tracing::warn!(plugin = %key, "a package has the key of a plugin of this build; neither runs until the package is removed");
    }
    let records: Vec<ExtensionRecord> = records
        .iter()
        .filter(|record| record.group != ExtensionGroup::Plugins.as_str() || !replaced.contains(&record.key))
        .cloned()
        .collect();
    let records = records.as_slice();
    let mut extensions = installed_extensions(sources.kinds, records, flags);
    for plugin in sources.bundled.all() {
        let Some(manifest) = plugin.manifest() else { continue };
        // WHY off beside a package of the same key: the switch was set for that package, nobody turned this plugin on.
        let (enabled_globally, store_flags) = if replaced.contains(&manifest.key) {
            (false, BTreeMap::new())
        } else {
            flags_of(flags, ExtensionGroup::Plugins, &manifest.key)
        };
        extensions.push(ActiveExtension {
            group: ExtensionGroup::Plugins,
            key: manifest.key.clone(),
            tier: Tier::Bundled,
            version: manifest.version.clone(),
            path: PathBuf::new(),
            manifest: Arc::clone(manifest),
            enabled_globally,
            store_flags,
        });
        snapshot = snapshot.with_bundled_menu(&manifest.key, plugin.menu_items().to_vec());
    }
    for (record, row) in running_services(records, sources.services) {
        let Some(manifest) = row.manifest.as_deref().and_then(|m| parse(m.as_bytes()).ok()) else {
            tracing::warn!(service = %record.key, "approved service manifest is unreadable; not served");
            continue;
        };
        let (enabled_globally, store_flags) = flags_of(flags, ExtensionGroup::Plugins, &record.key);
        extensions.push(ActiveExtension {
            group: ExtensionGroup::Plugins,
            key: record.key.clone(),
            tier: Tier::Service,
            version: manifest.manifest.version.clone(),
            path: PathBuf::new(),
            manifest: Arc::new(manifest.manifest),
            enabled_globally,
            store_flags,
        });
        let endpoint = ServiceEndpoint {
            base_url: row.base_url.clone(),
            allow_private_network: row.allow_private_network,
        };
        snapshot = snapshot.with_service(&record.key, endpoint);
    }
    extensions.sort_by(|a, b| (a.group, &a.key).cmp(&(b.group, &b.key)));
    snapshot.extensions = extensions;
    snapshot
}

/// Plugin keys turned on (GLOBAL) that have neither a record nor a declaration in this binary — a bundled plugin
/// left out of the build (US-PLG-active-requires-source AC2: not served, reported).
///
/// AI-DLC: unit plugin-manager · story US-PLG-active-requires-source
pub fn flags_without_source(
    bundled: &BundledPlugins,
    records: &[ExtensionRecord],
    flags: &[(String, String, String, bool)],
) -> Vec<String> {
    let mut keys: Vec<String> = flags
        .iter()
        .filter(|(group, _, store, on)| *on && store == StoreId::GLOBAL && group == ExtensionGroup::Plugins.as_str())
        .map(|(_, key, _, _)| key.clone())
        .filter(|key| bundled.get(key).is_none())
        .filter(|key| {
            !records
                .iter()
                .any(|r| r.group == ExtensionGroup::Plugins.as_str() && &r.key == key)
        })
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// Activated service records with their row, when the circuit is closed.
fn running_services<'a>(
    records: &'a [ExtensionRecord],
    services: &'a [ServiceRow],
) -> impl Iterator<Item = (&'a ExtensionRecord, &'a ServiceRow)> {
    records
        .iter()
        .filter(|r| r.tier() == Some(Tier::Service) && r.group() == Some(ExtensionGroup::Plugins))
        .filter(|r| r.active().is_some())
        .filter_map(|r| services.iter().find(|s| s.key == r.key).map(|s| (r, s)))
        .filter(|(_, s)| s.circuit() == Circuit::Closed)
}

/// P0 / P1 extensions with an active version whose source is intact.
fn installed_extensions(
    kinds: &ExtensionKinds,
    records: &[ExtensionRecord],
    flags: &[(String, String, String, bool)],
) -> Vec<ActiveExtension> {
    let mut extensions = Vec::new();
    for record in records {
        let (Some(group), Some(tier), Some(version)) = (record.group(), record.tier(), record.active()) else {
            continue;
        };
        let Some(kind) = kinds.get(group, tier) else {
            continue;
        };
        let Some(path) = version_dir(kind.storage(), &record.key, &version) else {
            continue;
        };
        let Some(manifest) = read_manifest(&path, record) else {
            continue;
        };
        let (enabled_globally, store_flags) = flags_of(flags, group, &record.key);
        extensions.push(ActiveExtension {
            group,
            key: record.key.clone(),
            tier,
            version,
            path,
            manifest: Arc::new(manifest),
            enabled_globally,
            store_flags,
        });
    }
    extensions
}

/// The checked manifest of an active version; `None` (logged) when the source is missing or no longer matches.
fn read_manifest(dir: &std::path::Path, record: &ExtensionRecord) -> Option<Manifest> {
    let path = dir.join(MANIFEST_FILE);
    let bytes = match fs::metadata(&path) {
        Ok(meta) if meta.len() <= MAX_MANIFEST_BYTES as u64 => fs::read(&path).ok(),
        _ => None,
    };
    let manifest = bytes.and_then(|b| parse(&b).ok()).map(|p| p.manifest);
    let consistent = manifest.as_ref().is_some_and(|m| {
        m.key == record.key && Some(m.version.clone()) == record.active() && m.group.as_str() == record.group
    });
    if !consistent {
        tracing::warn!(extension = %record.key, group = %record.group, "active extension source is missing or altered; not served");
        return None;
    }
    manifest
}

/// The running extensions of the process, refreshed through the `extensions` cache version.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub struct ActiveExtensions {
    kinds: ExtensionKinds,
    bundled: BundledPlugins,
    shipped_templates: Vec<ShippedTemplate>,
    memo: VersionedMemo<Arc<ActiveSnapshot>>,
}

impl ActiveExtensions {
    /// Snapshot service over `kinds`, checking the shared version at most every `interval_ms`.
    pub fn new(kinds: ExtensionKinds, interval_ms: u64) -> Self {
        Self {
            kinds,
            bundled: BundledPlugins::default(),
            shipped_templates: Vec::new(),
            memo: VersionedMemo::new(interval_ms),
        }
    }

    /// The same service with the bundled plugins compiled into the binary.
    #[must_use]
    pub fn with_bundled(mut self, bundled: BundledPlugins) -> Self {
        self.bundled = bundled;
        self
    }

    /// The bundled plugins of this binary.
    pub fn bundled(&self) -> &BundledPlugins {
        &self.bundled
    }

    /// The same service with the templates shipped in the binary (listed by the extension screen).
    ///
    /// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
    #[must_use]
    pub fn with_shipped_templates(mut self, templates: Vec<ShippedTemplate>) -> Self {
        self.shipped_templates = templates;
        self
    }

    /// The templates shipped in the binary.
    pub fn shipped_templates(&self) -> &[ShippedTemplate] {
        &self.shipped_templates
    }

    /// Snapshot service with the default check interval (1 s).
    pub fn with_default_interval(kinds: ExtensionKinds) -> Self {
        Self::new(kinds, DEFAULT_CHECK_INTERVAL_MS)
    }

    /// The installable kinds.
    pub fn kinds(&self) -> &ExtensionKinds {
        &self.kinds
    }

    /// Current snapshot; an empty snapshot (nothing runs) when it cannot be loaded and none is cached.
    pub async fn current(&self) -> Arc<ActiveSnapshot> {
        match self.memo.get(EXTENSIONS_CACHE_GROUP, || self.load()).await {
            Ok(snapshot) => snapshot,
            Err(error) => {
                tracing::error!(%error, "running extensions cannot be read; none is served");
                Arc::new(ActiveSnapshot::default())
            }
        }
    }

    /// Makes the next read check the shared version at once (after this process changed something).
    pub fn expire(&self) {
        self.memo.expire();
    }

    /// Loads a fresh snapshot from the database and the disk, leaving the kept one as it is.
    ///
    /// # Errors
    ///
    /// [`DomainError`] when the records, flags or services cannot be read.
    pub(super) async fn load(&self) -> Result<Arc<ActiveSnapshot>, DomainError> {
        let records = all_records().await.map_err(|e| unavailable("extension records", &e))?;
        let flags = all_flags().await.map_err(|e| unavailable("extension flags", &e))?;
        let services = if records.iter().any(|r| r.tier() == Some(Tier::Service)) {
            all_services()
                .await
                .map_err(|e| unavailable("extension services", &e))?
        } else {
            Vec::new()
        };
        let kinds = self.kinds.clone();
        let bundled = self.bundled.clone();
        let snapshot = laravel::task::spawn_blocking(move || {
            let sources = SnapshotSources {
                kinds: &kinds,
                bundled: &bundled,
                services: &services,
            };
            build_full_snapshot(&sources, &records, &flags)
        })
        .await
        .map_err(|e| unavailable("extension sources", &laravel::Error::from(e)))?;
        Ok(Arc::new(snapshot))
    }
}
