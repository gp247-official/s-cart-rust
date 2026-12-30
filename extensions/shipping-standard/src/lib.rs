//! Flat-rate shipping for S-Cart (bundled plugin `ShippingStandard`): one fee per store, free from a threshold, quoted
//! through the shop's shipping capability. It only quotes — no shipments, labels or tracking — and is the smallest
//! example of a shipping provider. Turning it on or off per store is done from the admin Extensions screen.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-adr ADR-shop-shipping-bundled-standard-provider
// @aidlc-adr ADR-plugin-manager-bundled-plugin-toggle

pub mod config;
pub mod provider;

use std::sync::Arc;

use gp247_core::plugin_manager::application::bundled::{BundledPlugin, declare_bundled};
use gp247_core::plugin_manager::application::capabilities::{ProviderOwner, RegisteredProvider, register_provider};
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_shop::shipping::ShippingCapability;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use provider::StandardShipping;

/// Extension key (`configKey` of the manifest) — the key its on/off flags and settings are stored under.
pub const CONFIG_KEY: &str = "ShippingStandard";

/// Release number of this plugin.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The manifest of the plugin (`gp247.json`), compiled in.
pub const MANIFEST: &[u8] = include_bytes!("../gp247.json");

/// The registration of the provider, owned by the `ShippingStandard` extension so it runs only where it is on.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub fn registered_provider() -> RegisteredProvider<ShippingCapability> {
    RegisteredProvider {
        id: CONFIG_KEY.to_string(),
        owner: ProviderOwner::Extension {
            group: ExtensionGroup::Plugins,
            key: CONFIG_KEY.to_string(),
        },
        spec_version: 1,
        order: 0,
        provider: Arc::new(StandardShipping),
    }
}

/// Entry point that wires the plugin into an application.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub struct ShippingStandardServiceProvider;

impl ServiceProvider for ShippingStandardServiceProvider {
    /// Declares the plugin to the extension manager (off until an administrator turns it on), its settings screen
    /// and its provider to the shipping capability.
    fn config(&self, config: &mut Config, _env: &Env) {
        declare_bundled(
            config,
            BundledPlugin::from_manifest(include_str!("../gp247.json")).menu(config::menu_item()),
        );
        config::declare_admin(config);
        if let Err(error) = register_provider(config, registered_provider()) {
            // WHY: a refused provider only removes this carrier from checkout; the application still starts.
            tracing::error!(%error, "ShippingStandard provider not registered");
        }
    }

    /// Mounts the settings screen.
    fn register(&self, app: &mut Registrar) {
        config::mount_admin(app);
    }
}
