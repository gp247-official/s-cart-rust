//! Bundled plugins (P4): crates compiled into the binary declare themselves with their embedded `gp247.json`
//! from their provider's `register`/`config` hook; the core locks the declarations at boot. Whether one runs for a
//! store is the same `gp247_admin_config` flag as templates and declarative plugins, off until an administrator
//! turns it on (ADR-plugin-manager-bundled-plugin-toggle).
//!
//! Contract for the crates that ship a bundled plugin:
//! - declare it: `declare_bundled(config, BundledPlugin::from_manifest(include_str!("../gp247.json")).menu(…))`;
//! - register capability providers with `ProviderOwner::Extension { group: Plugins, key: <configKey> }`;
//! - wrap its routes in the `extension_enabled` middleware; its jobs and listeners check
//!   `ActiveSnapshot::is_enabled` before working.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-plugin-manager-bundled-plugin-toggle

use std::collections::BTreeSet;
use std::sync::Arc;

use laravel::config::Config;

use crate::admin_shell::domain::registry::MenuItem;
use crate::plugin_manager::domain::manifest::{Manifest, parse};
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};

/// A bundled plugin as its crate declared it; problems surface when the core locks the declarations.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
#[derive(Debug, Clone)]
pub struct BundledPlugin {
    manifest: Result<Arc<Manifest>, String>,
    menu: Vec<MenuItem>,
}

impl BundledPlugin {
    /// A bundled plugin from its `gp247.json` (`tier: "bundled"`, `configGroup: "Plugins"`).
    pub fn from_manifest(json: &str) -> Self {
        let manifest = match parse(json.as_bytes()) {
            Ok(parsed) if parsed.manifest.tier != Tier::Bundled => Err(format!(
                "{} is not a bundled plugin (tier {})",
                parsed.manifest.key, parsed.manifest.tier
            )),
            Ok(parsed) if parsed.manifest.group != ExtensionGroup::Plugins => {
                Err(format!("{} must be in the Plugins group", parsed.manifest.key))
            }
            Ok(parsed) => Ok(Arc::new(parsed.manifest)),
            Err(problems) => Err(format!(
                "invalid bundled manifest: {}",
                problems.iter().map(|p| p.to_string()).collect::<Vec<_>>().join("; ")
            )),
        };
        Self {
            manifest,
            menu: Vec::new(),
        }
    }

    /// Adds an admin menu item shown only where the plugin runs.
    #[must_use]
    pub fn menu(mut self, item: MenuItem) -> Self {
        self.menu.push(item);
        self
    }

    /// The manifest, when it was valid.
    pub fn manifest(&self) -> Option<&Arc<Manifest>> {
        self.manifest.as_ref().ok()
    }

    /// Its key (`configKey`), when the manifest was valid.
    pub fn key(&self) -> Option<&str> {
        self.manifest().map(|m| m.key.as_str())
    }

    /// Its menu items.
    pub fn menu_items(&self) -> &[MenuItem] {
        &self.menu
    }
}

/// The bundled plugins of this binary, locked at boot.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
#[derive(Debug, Clone, Default)]
pub struct BundledPlugins(Arc<Vec<BundledPlugin>>);

impl BundledPlugins {
    /// Locks `plugins`.
    ///
    /// # Errors
    ///
    /// Every invalid manifest and every key declared twice.
    pub fn new(plugins: Vec<BundledPlugin>) -> Result<Self, Vec<String>> {
        let mut problems = Vec::new();
        let mut seen = BTreeSet::new();
        for plugin in &plugins {
            match &plugin.manifest {
                Err(problem) => problems.push(problem.clone()),
                Ok(manifest) if !seen.insert(manifest.key.clone()) => {
                    problems.push(format!("bundled plugin {} is declared twice", manifest.key));
                }
                Ok(_) => {}
            }
        }
        if problems.is_empty() {
            let mut plugins = plugins;
            plugins.sort_by(|a, b| a.key().cmp(&b.key()));
            Ok(Self(Arc::new(plugins)))
        } else {
            Err(problems)
        }
    }

    /// Every bundled plugin, by key.
    pub fn all(&self) -> &[BundledPlugin] {
        &self.0
    }

    /// The bundled plugin `key`.
    pub fn get(&self, key: &str) -> Option<&BundledPlugin> {
        self.0.iter().find(|p| p.key() == Some(key))
    }
}

/// Declarations made so far, kept in the application's configuration until the core locks them.
#[derive(Clone, Default)]
struct DeclaredBundled(Vec<BundledPlugin>);

/// Declares a bundled plugin from a crate provider's `config` hook (before the core's `register`).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
pub fn declare_bundled(config: &mut Config, plugin: BundledPlugin) {
    if config.get::<DeclaredBundled>().is_none() {
        config.set(DeclaredBundled::default());
    }
    if let Some(declared) = config.get_mut::<DeclaredBundled>() {
        declared.0.push(plugin);
    }
}

/// Locks the bundled plugins declared in `config`.
///
/// # Errors
///
/// As [`BundledPlugins::new`].
pub fn lock_bundled(config: &Config) -> Result<BundledPlugins, Vec<String>> {
    BundledPlugins::new(config.get::<DeclaredBundled>().map(|d| d.0.clone()).unwrap_or_default())
}

/// A template shipped inside the binary (P0 data embedded by the application), as the extension screen lists it:
/// always present, never turned off or uninstalled (ADR-frontend-template-dev-bundled-default-template).
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShippedTemplate {
    /// `configKey`.
    pub key: String,
    /// Display name.
    pub name: String,
    /// Version shipped.
    pub version: String,
    /// Author.
    pub auth: Option<String>,
    /// Link.
    pub link: Option<String>,
}

/// Shipped templates declared so far.
#[derive(Clone, Default)]
struct DeclaredShippedTemplates(Vec<ShippedTemplate>);

/// Declares a template shipped in the binary, from a provider's `config` hook (the front crate does it for the
/// application).
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub fn declare_shipped_template(config: &mut Config, template: ShippedTemplate) {
    if config.get::<DeclaredShippedTemplates>().is_none() {
        config.set(DeclaredShippedTemplates::default());
    }
    if let Some(declared) = config.get_mut::<DeclaredShippedTemplates>() {
        declared.0.retain(|t| t.key != template.key);
        declared.0.push(template);
    }
}

/// The shipped templates declared in `config`, by key.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub fn shipped_templates(config: &Config) -> Vec<ShippedTemplate> {
    let mut templates = config
        .get::<DeclaredShippedTemplates>()
        .map(|d| d.0.clone())
        .unwrap_or_default();
    templates.sort_by(|a, b| a.key.cmp(&b.key));
    templates
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(key: &str, tier: &str, group: &str) -> String {
        format!(
            r#"{{"manifestVersion":1,"platforms":["rust"],"tier":"{tier}","configGroup":"{group}","configKey":"{key}",
            "configCode":"Shipping","name":"{key}","version":"1.0.0","requireCore":["1.0"],
            "capabilities":[{{"name":"address","version":1}}]}}"#
        )
    }

    #[test]
    fn a_valid_bundled_manifest_is_declared_with_its_menu() {
        let plugin = BundledPlugin::from_manifest(&manifest("AddressVN", "bundled", "Plugins")).menu(MenuItem::link(
            "address.vn",
            "address.vn",
            "address-vn",
        ));
        assert_eq!(plugin.key(), Some("AddressVN"));
        assert_eq!(plugin.menu_items().len(), 1);
        let locked = BundledPlugins::new(vec![plugin]).expect("valid");
        assert!(locked.get("AddressVN").is_some());
        assert!(locked.get("Other").is_none());
    }

    #[test]
    fn wrong_tiers_groups_broken_manifests_and_duplicates_stop_the_boot() {
        let problems = BundledPlugins::new(vec![
            BundledPlugin::from_manifest(&manifest("Alpha", "declarative", "Plugins")),
            BundledPlugin::from_manifest("{"),
            BundledPlugin::from_manifest(&manifest("Beta", "bundled", "Plugins")),
            BundledPlugin::from_manifest(&manifest("Beta", "bundled", "Plugins")),
        ])
        .unwrap_err();
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("declared twice")));
        assert!(BundledPlugins::new(Vec::new()).expect("empty").all().is_empty());
    }
}
