//! The catalog of the management screen and `gp247:ext-list`: every extension of the four tiers with its state.
//! Templates and declarative plugins come from the records and the version directories; bundled plugins (P4) from
//! the declarations compiled into the binary; external services (P2) from their records and service rows (B5b).
//! Each tier names what it cannot do.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-001
// @aidlc-story US-PLG-config-code-filter
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-extension-tier-model
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-story US-plugin-manager-external-service-registration

use std::collections::BTreeMap;
use std::fs;

use serde::Serialize;

use super::active::ActiveExtensions;
use super::bundled::{BundledPlugins, ShippedTemplate};
use super::kinds::{OnDiskVersion, scan_storage};
use super::records::{ExtensionRecord, all_flags, all_records};
use super::service_records::{ServiceRow, all_services};
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::domain::config_group::{CONFIG_GROUPS, config_group};
use crate::plugin_manager::domain::manifest::{MAX_MANIFEST_BYTES, Manifest, StoreScope, parse};
use crate::plugin_manager::domain::package_paths::MANIFEST_FILE;
use crate::plugin_manager::domain::presence::{Presence, presence};
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use crate::plugin_manager::domain::version::Version;

/// One line of the catalog.
///
/// AI-DLC: unit plugin-manager · story US-PLG-001
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogEntry {
    /// `Plugins` / `Templates`.
    pub group: String,
    /// Tier name.
    pub tier: String,
    /// Tier label (`P0`, `P1`, `P2`, `P4`).
    pub tier_label: String,
    /// Translation key of what the tier cannot do.
    pub limits: String,
    /// Key.
    pub key: String,
    /// Display name.
    pub name: String,
    /// `configCode`.
    pub code: String,
    /// Configuration group of `code` (filter of the plugin list).
    pub config_group: &'static str,
    /// Version running.
    pub active_version: Option<String>,
    /// Version waiting for approval.
    pub pending_version: Option<String>,
    /// Versions on disk.
    pub on_disk: Vec<String>,
    /// Presence state.
    pub presence: Option<Presence>,
    /// GLOBAL flag.
    pub enabled: bool,
    /// Store-scoped extension.
    pub store_scoped: bool,
    /// Approved permissions.
    pub permissions: Vec<String>,
    /// Author.
    pub auth: Option<String>,
    /// Link.
    pub link: Option<String>,
    /// Can be changed from the screens.
    pub manageable: bool,
    /// Paid extension that takes a per-plugin license.
    pub licensed: bool,
    /// State of an external service (P2 only).
    pub service: Option<ServiceState>,
}

/// What the screens show of an external service.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServiceState {
    /// Base URL.
    pub base_url: String,
    /// Allowed on a private network.
    pub allow_private_network: bool,
    /// `closed` (offered) or `open` (hidden after failures).
    pub circuit: String,
    /// Code of the last failure.
    pub last_error: Option<String>,
    /// Version the service reported in its last health answer.
    pub reported_version: Option<String>,
    /// Capabilities of the running manifest (`name@version`).
    pub capabilities: Vec<String>,
    /// Capabilities waiting for approval.
    pub pending_capabilities: Vec<String>,
    /// Permissions of the pending manifest (shown before approval).
    pub pending_permissions: Vec<String>,
    /// Approval hash of the pending manifest.
    pub pending_hash: Option<String>,
}

/// Translation key of what `tier` cannot do.
fn limits_of(tier: Tier) -> String {
    format!("plugin.tier.{}.limits", tier.as_str())
}

/// Reads the manifest in `dir` (None when unreadable).
fn manifest_in(dir: &std::path::Path) -> Option<Manifest> {
    let path = dir.join(MANIFEST_FILE);
    let meta = fs::metadata(&path).ok()?;
    if meta.len() > MAX_MANIFEST_BYTES as u64 {
        return None;
    }
    parse(&fs::read(&path).ok()?).ok().map(|p| p.manifest)
}

/// Builds the catalog lines of one group from records, flags and what is on disk (blocking file reads).
///
/// AI-DLC: unit plugin-manager · story US-PLG-001
pub fn package_entries(
    group: ExtensionGroup,
    on_disk: &[OnDiskVersion],
    records: &[ExtensionRecord],
    flags: &[(String, String, String, bool)],
) -> Vec<CatalogEntry> {
    let mut keys: BTreeMap<String, Vec<&OnDiskVersion>> = BTreeMap::new();
    for found in on_disk {
        keys.entry(found.key.clone()).or_default().push(found);
    }
    for record in records
        .iter()
        .filter(|r| r.group() == Some(group) && r.tier() != Some(Tier::Service))
    {
        keys.entry(record.key.clone()).or_default();
    }
    let mut entries = Vec::new();
    for (key, versions) in keys {
        let record = records.iter().find(|r| r.group() == Some(group) && r.key == key);
        let disk: Vec<Version> = versions.iter().map(|v| v.version.clone()).collect();
        let state = presence(record.map(ExtensionRecord::view).as_ref(), &disk);
        let shown = record
            .and_then(|r| r.active().or_else(|| r.pending()))
            .or_else(|| disk.iter().max().cloned());
        let manifest = shown
            .as_ref()
            .and_then(|v| versions.iter().find(|d| &d.version == v))
            .and_then(|d| manifest_in(&d.path));
        let tier = record
            .and_then(ExtensionRecord::tier)
            .or_else(|| manifest.as_ref().map(|m| m.tier))
            .unwrap_or(if group == ExtensionGroup::Templates {
                Tier::Template
            } else {
                Tier::Declarative
            });
        let enabled = flags
            .iter()
            .any(|(g, k, store, on)| g == group.as_str() && *k == key && store == StoreId::GLOBAL && *on);
        entries.push(CatalogEntry {
            group: group.as_str().to_string(),
            tier: tier.as_str().to_string(),
            tier_label: tier.label().to_string(),
            limits: limits_of(tier),
            name: manifest.as_ref().map_or_else(|| key.clone(), |m| m.name.clone()),
            code: manifest.as_ref().map(|m| m.code.clone()).unwrap_or_default(),
            config_group: config_group(manifest.as_ref().map_or("", |m| m.code.as_str())),
            active_version: record.and_then(|r| r.active_version.clone()),
            pending_version: record.and_then(|r| r.pending_version.clone()),
            on_disk: disk.iter().map(|v| v.as_str().to_string()).collect(),
            presence: Some(state),
            enabled,
            store_scoped: manifest.as_ref().is_some_and(|m| m.store_scope == StoreScope::Store),
            permissions: record
                .map(|r| r.approved_permissions().names().to_vec())
                .unwrap_or_default(),
            auth: manifest.as_ref().and_then(|m| m.auth.clone()),
            link: manifest.as_ref().and_then(|m| m.link.clone()),
            manageable: true,
            licensed: manifest.as_ref().is_some_and(|m| m.licensed),
            service: None,
            key,
        });
    }
    entries
}

/// Whether `(Plugins, key)` is on globally.
fn enabled_globally(flags: &[(String, String, String, bool)], key: &str) -> bool {
    flags
        .iter()
        .any(|(g, k, store, on)| g == ExtensionGroup::Plugins.as_str() && *k == key && store == StoreId::GLOBAL && *on)
}

/// Catalog lines of the bundled plugins of this binary (P4): turned on and off, never uninstalled.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
pub fn bundled_entries(bundled: &BundledPlugins, flags: &[(String, String, String, bool)]) -> Vec<CatalogEntry> {
    bundled
        .all()
        .iter()
        .filter_map(|plugin| plugin.manifest())
        .map(|manifest| CatalogEntry {
            group: ExtensionGroup::Plugins.as_str().to_string(),
            tier: Tier::Bundled.as_str().to_string(),
            tier_label: Tier::Bundled.label().to_string(),
            limits: limits_of(Tier::Bundled),
            key: manifest.key.clone(),
            name: manifest.name.clone(),
            code: manifest.code.clone(),
            config_group: config_group(&manifest.code),
            active_version: Some(manifest.version.as_str().to_string()),
            pending_version: None,
            on_disk: Vec::new(),
            presence: None,
            enabled: enabled_globally(flags, &manifest.key),
            store_scoped: manifest.store_scope == StoreScope::Store,
            permissions: Vec::new(),
            auth: manifest.auth.clone(),
            link: manifest.link.clone(),
            manageable: true,
            licensed: manifest.licensed,
            service: None,
        })
        .collect()
}

/// Catalog lines of the templates shipped in the binary that no installed package of the same key already lists:
/// always running, nothing to turn off or uninstall (ADR-frontend-template-dev-bundled-default-template).
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub fn shipped_template_entries(shipped: &[ShippedTemplate], listed: &[CatalogEntry]) -> Vec<CatalogEntry> {
    shipped
        .iter()
        .filter(|template| {
            // WHY: the storefront serves the shipped version unless an installed one runs at a higher or equal
            // version (resolver `with_bundled`); list the one that serves.
            let shipped = Version::parse(&template.version);
            !listed.iter().any(|e| {
                e.group == ExtensionGroup::Templates.as_str()
                    && e.key == template.key
                    && e.enabled
                    && e.active_version
                        .as_deref()
                        .and_then(Version::parse)
                        .is_some_and(|installed| shipped.as_ref().is_some_and(|shipped| &installed >= shipped))
            })
        })
        .map(|template| CatalogEntry {
            group: ExtensionGroup::Templates.as_str().to_string(),
            tier: Tier::Template.as_str().to_string(),
            tier_label: Tier::Template.label().to_string(),
            limits: limits_of(Tier::Template),
            key: template.key.clone(),
            name: template.name.clone(),
            code: template.key.clone(),
            config_group: config_group(""),
            active_version: Some(template.version.clone()),
            pending_version: None,
            on_disk: Vec::new(),
            presence: None,
            enabled: true,
            store_scoped: false,
            permissions: Vec::new(),
            auth: template.auth.clone(),
            link: template.link.clone(),
            manageable: false,
            licensed: false,
            service: None,
        })
        .collect()
}

/// `name@version` of the capabilities of a manifest text.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub fn capabilities_of(text: Option<&str>) -> Vec<String> {
    text.and_then(|t| parse(t.as_bytes()).ok())
        .map(|p| {
            p.manifest
                .capabilities
                .iter()
                .map(|c| format!("{}@{}", c.name, c.version))
                .collect()
        })
        .unwrap_or_default()
}

/// Catalog lines of the external services (P2).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub fn service_entries(
    records: &[ExtensionRecord],
    flags: &[(String, String, String, bool)],
    services: &[ServiceRow],
) -> Vec<CatalogEntry> {
    records
        .iter()
        .filter(|r| r.tier() == Some(Tier::Service))
        .filter_map(|record| {
            let row = services.iter().find(|s| s.key == record.key)?;
            let shown = row.manifest.as_deref().or(row.pending_manifest.as_deref());
            let manifest = shown.and_then(|t| parse(t.as_bytes()).ok()).map(|p| p.manifest);
            Some(CatalogEntry {
                group: ExtensionGroup::Plugins.as_str().to_string(),
                tier: Tier::Service.as_str().to_string(),
                tier_label: Tier::Service.label().to_string(),
                limits: limits_of(Tier::Service),
                key: record.key.clone(),
                name: manifest.as_ref().map_or_else(|| record.key.clone(), |m| m.name.clone()),
                code: manifest.as_ref().map(|m| m.code.clone()).unwrap_or_default(),
                config_group: config_group(manifest.as_ref().map_or("", |m| m.code.as_str())),
                active_version: record.active_version.clone(),
                pending_version: record.pending_version.clone(),
                on_disk: Vec::new(),
                presence: None,
                enabled: enabled_globally(flags, &record.key),
                store_scoped: manifest.as_ref().is_some_and(|m| m.store_scope == StoreScope::Store),
                permissions: record.approved_permissions().names().to_vec(),
                auth: manifest.as_ref().and_then(|m| m.auth.clone()),
                link: manifest.as_ref().and_then(|m| m.link.clone()),
                manageable: true,
                licensed: manifest.as_ref().is_some_and(|m| m.licensed),
                service: Some(ServiceState {
                    base_url: row.base_url.clone(),
                    allow_private_network: row.allow_private_network,
                    circuit: row.circuit.clone(),
                    last_error: row.last_error.clone(),
                    reported_version: row.reported_version.clone(),
                    capabilities: capabilities_of(row.manifest.as_deref()),
                    pending_capabilities: capabilities_of(row.pending_manifest.as_deref()),
                    pending_permissions: record
                        .pending_permissions()
                        .map(|p| p.names().to_vec())
                        .unwrap_or_default(),
                    pending_hash: record.pending_permissions_hash.clone(),
                }),
            })
        })
        .collect()
}

/// The whole catalog, optionally limited to `group`, sorted by group, tier then key.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-001
pub async fn catalog(active: &ActiveExtensions, group: Option<ExtensionGroup>) -> laravel::Result<Vec<CatalogEntry>> {
    let records = all_records().await?;
    let flags = all_flags().await?;
    let services = if records.iter().any(|r| r.tier() == Some(Tier::Service)) {
        all_services().await?
    } else {
        Vec::new()
    };
    let extra = if group.is_none_or(|g| g == ExtensionGroup::Plugins) {
        let mut extra = bundled_entries(active.bundled(), &flags);
        extra.extend(service_entries(&records, &flags, &services));
        extra
    } else {
        Vec::new()
    };
    let kinds: Vec<(ExtensionGroup, std::path::PathBuf)> = active
        .kinds()
        .all()
        .iter()
        .filter(|k| group.is_none_or(|g| g == k.group()))
        .map(|k| (k.group(), k.storage().to_path_buf()))
        .collect();
    let mut entries = laravel::task::spawn_blocking(move || {
        let mut entries = Vec::new();
        for (group, storage) in kinds {
            entries.extend(package_entries(group, &scan_storage(&storage), &records, &flags));
        }
        entries
    })
    .await?;
    entries.extend(extra);
    if group.is_none_or(|g| g == ExtensionGroup::Templates) {
        let shipped = shipped_template_entries(active.shipped_templates(), &entries);
        entries.extend(shipped);
    }
    entries.sort_by(|a, b| (&a.group, &a.tier, &a.key).cmp(&(&b.group, &b.tier, &b.key)));
    Ok(entries)
}

/// Each configuration group, in display order, with how many of `entries` fall in it (any state).
///
/// AI-DLC: unit plugin-manager · story US-PLG-config-code-filter
pub fn group_counts(entries: &[CatalogEntry]) -> Vec<(&'static str, usize)> {
    CONFIG_GROUPS
        .iter()
        .map(|group| (*group, entries.iter().filter(|e| e.config_group == *group).count()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped(key: &str) -> ShippedTemplate {
        ShippedTemplate {
            key: key.into(),
            name: format!("{key} template"),
            version: "1.0.0".into(),
            auth: Some("GP247".into()),
            link: None,
        }
    }

    #[test]
    fn a_shipped_template_is_listed_as_running_and_not_manageable_unless_installed_too() {
        let installed = shipped_template_entries(&[shipped("Installed")], &[]);
        let entries = shipped_template_entries(&[shipped("GP247Front"), shipped("Installed")], &installed);
        assert_eq!(entries.len(), 1, "a key running at the same version is listed once");
        let mut older = installed.clone();
        older[0].active_version = Some("0.9.0".into());
        assert_eq!(shipped_template_entries(&[shipped("Installed")], &older).len(), 1);
        let mut off = installed.clone();
        off[0].enabled = false;
        assert_eq!(shipped_template_entries(&[shipped("Installed")], &off).len(), 1);
        let entry = &entries[0];
        assert_eq!(
            (entry.group.as_str(), entry.key.as_str(), entry.tier_label.as_str()),
            ("Templates", "GP247Front", "P0")
        );
        assert_eq!(entry.active_version.as_deref(), Some("1.0.0"));
        assert!(entry.enabled && !entry.manageable && entry.presence.is_none());
    }
}
