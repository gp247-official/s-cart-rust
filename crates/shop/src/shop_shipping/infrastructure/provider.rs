//! Wiring of the shipping Unit: the provider registry every crate declared into, locked into the container, and the
//! item resolvers registered at boot.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

use std::sync::Arc;

use gp247_core::plugin_manager::application::capabilities::register_service_adapter;
use laravel::config::Config;
use laravel::container::Registrar;

use crate::shop_shipping::application::items::ItemResolvers;
use crate::shop_shipping::application::providers::ShippingProviders;
use crate::shop_shipping::application::service_adapter::ServiceShipping;
use crate::shop_shipping::contract::ShippingCapability;
use gp247_core::plugin_manager::application::capabilities::declared_providers;

/// Configuration hook of the Unit: external shipping services join the capability through the shop's adapter.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-external-adapter
pub fn config(config: &mut Config) {
    super::routes::declare_admin(config);
    register_service_adapter::<ShippingCapability>(config, Arc::new(|handle| Arc::new(ServiceShipping::new(handle))));
}

/// Registers the shipping providers and item resolvers declared so far (every `config` hook has run).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub fn register(app: &mut Registrar) {
    let registry = declared_providers::<ShippingCapability>(app.config());
    app.instance(ShippingProviders::new(registry));
    let resolvers = app.config().get::<ItemResolvers>().cloned().unwrap_or_default();
    app.instance(resolvers);
    super::routes::mount_webhook(app);
    super::routes::mount_admin(app);
    super::schedule::register(app);
}
