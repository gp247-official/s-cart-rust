//! Vietnamese addresses for S-Cart (bundled plugin `AddressVN`): the two-level administrative units — provinces,
//! then wards, communes and special zones — compiled into the binary and offered to every address form through
//! the shop's address capability. Turning it on or off per store is done from the admin Extensions screen.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-bundled-vn-provider
// @aidlc-adr ADR-shop-address-bundled-vn-catalog
// @aidlc-adr ADR-plugin-manager-bundled-plugin-toggle

pub mod catalog;
pub mod provider;

use std::sync::Arc;

use gp247_core::plugin_manager::application::bundled::{BundledPlugin, declare_bundled};
use gp247_core::plugin_manager::application::capabilities::{ProviderOwner, RegisteredProvider, register_provider};
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_shop::address::AddressCapability;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use provider::VietnamAddressProvider;

/// Extension key (`configKey` of the manifest) — the key its on/off flags are stored under.
pub const CONFIG_KEY: &str = "AddressVN";

/// Release number of this plugin.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The manifest of the plugin (`gp247.json`), compiled in.
pub const MANIFEST: &[u8] = include_bytes!("../gp247.json");

/// The registration of the provider, owned by the `AddressVN` extension so it runs only where it is switched on.
///
/// AI-DLC: unit shop-address · story US-shop-address-bundled-vn-provider
pub fn registered_provider() -> RegisteredProvider<AddressCapability> {
    RegisteredProvider {
        id: CONFIG_KEY.to_string(),
        owner: ProviderOwner::Extension {
            group: ExtensionGroup::Plugins,
            key: CONFIG_KEY.to_string(),
        },
        spec_version: 1,
        order: 0,
        provider: Arc::new(VietnamAddressProvider::bundled()),
    }
}

/// Entry point that wires the plugin into an application.
///
/// AI-DLC: unit shop-address · story US-shop-address-bundled-vn-provider
pub struct AddressVnServiceProvider;

impl ServiceProvider for AddressVnServiceProvider {
    /// Declares the plugin to the extension manager (off until an administrator turns it on) and its provider to
    /// the address capability.
    fn config(&self, config: &mut Config, _env: &Env) {
        declare_bundled(config, BundledPlugin::from_manifest(include_str!("../gp247.json")));
        if let Err(error) = register_provider(config, registered_provider()) {
            // WHY: a refused provider leaves Vietnamese addresses as free text; the application still starts.
            tracing::error!(%error, "AddressVN provider not registered");
        }
    }

    /// Nothing to register: the provider lives in the capability registry.
    fn register(&self, _app: &mut Registrar) {}
}
