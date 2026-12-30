//! Cash payment for S-Cart (bundled plugin `CashPayment`): the customer pays when the goods arrive. An order paid this
//! way is complete once placed; its money is recorded by an administrator, or by the carrier that collects it. It is the
//! smallest example of a payment gateway: no session, no refund, one note per store. Turning it on or off per store is
//! done from the admin Extensions screen.
// @aidlc-unit storefront
// @aidlc-story US-cash-payment-per-store-config
// @aidlc-adr ADR-storefront-checkout-payment-methods
// @aidlc-adr ADR-plugin-manager-bundled-plugin-toggle

pub mod config;
pub mod gateway;

use std::sync::Arc;

use gp247_core::plugin_manager::application::bundled::{BundledPlugin, declare_bundled};
use gp247_core::plugin_manager::application::capabilities::{ProviderOwner, RegisteredProvider, register_provider};
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_shop::payment::PaymentCapability;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use gateway::CashPayment;

/// Extension key (`configKey` of the manifest) — the key of the payment method on orders, and the one its on/off flags
/// and its note are stored under.
pub const CONFIG_KEY: &str = "CashPayment";

/// Release number of this plugin.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The manifest of the plugin (`gp247.json`), compiled in.
pub const MANIFEST: &[u8] = include_bytes!("../gp247.json");

/// The registration of the gateway, owned by the `CashPayment` extension so it is offered only where it is on.
///
/// AI-DLC: unit storefront · story US-cash-payment-per-store-config
pub fn registered_provider() -> RegisteredProvider<PaymentCapability> {
    RegisteredProvider {
        id: CONFIG_KEY.to_string(),
        owner: ProviderOwner::Extension {
            group: ExtensionGroup::Plugins,
            key: CONFIG_KEY.to_string(),
        },
        spec_version: 1,
        order: 0,
        provider: Arc::new(CashPayment),
    }
}

/// Entry point that wires the plugin into an application.
///
/// AI-DLC: unit storefront · story US-cash-payment-per-store-config
pub struct CashPaymentServiceProvider;

impl ServiceProvider for CashPaymentServiceProvider {
    /// Declares the plugin to the extension manager (off until an administrator turns it on), its settings screen and
    /// its gateway to the payment capability.
    fn config(&self, config: &mut Config, _env: &Env) {
        declare_bundled(
            config,
            BundledPlugin::from_manifest(include_str!("../gp247.json")).menu(config::menu_item()),
        );
        config::declare_admin(config);
        if let Err(error) = register_provider(config, registered_provider()) {
            // WHY: a refused provider only removes this method from checkout; the application still starts.
            tracing::error!(%error, "CashPayment gateway not registered");
        }
    }

    /// Mounts the settings screen.
    fn register(&self, app: &mut Registrar) {
        config::mount_admin(app);
    }
}
