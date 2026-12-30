//! Wiring of the address Unit: the provider registry every crate declared into, locked into the container, plus
//! the routes and admin entries of the Unit.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-provider-contract
// @aidlc-adr ADR-shop-address-capability-provider-contract

use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::plugin_manager::application::capabilities::declared_providers;
use laravel::config::Config;
use laravel::container::Registrar;

use crate::shop_address::application::providers::AddressProviders;
use crate::shop_address::contract::AddressCapability;

/// Configuration hook of the Unit.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
pub fn config(config: &mut Config) {
    if config.section::<CoreConfig>().routes_enabled {
        super::routes::declare_admin(config);
    }
}

/// Registers the address providers declared so far (every `config` hook has run) into the container.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
pub fn register(app: &mut Registrar) {
    let registry = declared_providers::<AddressCapability>(app.config());
    app.instance(AddressProviders::new(registry));
    let enabled = app.config().section::<CoreConfig>().routes_enabled;
    super::routes::mount_admin(app, enabled);
}
