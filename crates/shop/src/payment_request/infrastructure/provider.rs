//! Wiring of payment requests into the shop provider: the core `manual` gateway, the `payment` adapter of external
//! services, the built-in `free` purpose, and the locked registries.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-gateway-capability
// @aidlc-story US-payment-request-purpose-registry
// @aidlc-adr ADR-payment-request-gateway-capability
// @aidlc-adr ADR-payment-request-purpose-registry

use std::sync::Arc;

use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::compat_foundation::infrastructure::runtime_config::cipher;
use gp247_core::plugin_manager::application::capabilities::{
    Capability, ProviderOwner, RegisteredProvider, declared_providers, register_provider, register_service_adapter,
};
use laravel::config::Config;
use laravel::container::Registrar;

use super::service_gateway::ServicePaymentGateway;
use crate::payment_request::application::gateways::{Gateways, ManualGateway};
use crate::payment_request::application::public_link::LinkCipher;
use crate::payment_request::application::purposes::{FreePurpose, PurposeRegistry};
use crate::payment_request::contract::{DeclaredPurposes, PaymentCapability, register_purpose};
use crate::payment_request::domain::model::MANUAL_GATEWAY;

/// Registers what the Unit brings, from the shop provider's `config` hook.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
pub fn config(config: &mut Config) {
    let manual = RegisteredProvider::<PaymentCapability> {
        id: MANUAL_GATEWAY.to_string(),
        owner: ProviderOwner::Core,
        spec_version: PaymentCapability::VERSION,
        order: 0,
        provider: Arc::new(ManualGateway),
    };
    if let Err(error) = register_provider(config, manual) {
        tracing::error!(%error, "the manual payment gateway could not be registered");
    }
    register_service_adapter::<PaymentCapability>(
        config,
        Arc::new(|handle| Arc::new(ServicePaymentGateway::new(handle))),
    );
    if let Err(error) = register_purpose(config, ProviderOwner::Core, Arc::new(FreePurpose)) {
        tracing::error!(%error, "the free payment purpose could not be registered");
    }
    if config.section::<CoreConfig>().routes_enabled {
        super::routes::declare_admin(config);
    }
}

/// Locks the registries and the link cipher into the container, from the shop provider's `register` hook.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
pub fn register(app: &mut Registrar) {
    let gateways = declared_providers::<PaymentCapability>(app.config());
    let purposes = app.config().get::<DeclaredPurposes>().cloned().unwrap_or_default();
    let core = app.config().section::<CoreConfig>().clone();
    app.instance(Gateways::new(gateways));
    app.instance(PurposeRegistry::new(purposes.0));
    app.instance(LinkCipher(cipher(&core)));
    super::routes::mount_admin(app, core.routes_enabled);
}
