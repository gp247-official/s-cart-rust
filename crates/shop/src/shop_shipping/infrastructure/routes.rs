//! Routes of the shipping Unit: the carrier webhook outside the storefront group, and the admin screens (shipping
//! tab, order shipping panel) behind the admin fence.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-tracking-webhook
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

use laravel::container::Registrar;
use laravel::http::middleware::{LimitBody, Throttle};

use gp247_core::admin_shell::application::registry::admin_slots;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use laravel::config::Config;

use super::{admin_settings, admin_shipment, webhook};

/// Carrier calls (sync, documents) one administrator may start per minute.
const CARRIER_CALLS_PER_MINUTE: u32 = 30;

/// Largest carrier webhook body, in megabytes.
const WEBHOOK_BODY_MB: usize = 1;

/// Mounts `POST /{prefix}/{key}` for carrier webhooks (no session, no CSRF).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub fn mount_webhook(app: &mut Registrar) {
    let config = app.config().section::<crate::ShopConfig>().clone();
    if !config.routes_enabled {
        return;
    }
    let path = format!("/{}/{{key}}", config.shipping_webhook_prefix.trim_matches('/'));
    let per_minute = config.shipping_webhook_per_minute.max(1);
    app.routing().routes(move |route| {
        route
            .post(&path, webhook::receive)
            .middleware(LimitBody::megabytes(WEBHOOK_BODY_MB))
            .middleware(Throttle::per_minute(per_minute).bucket("shipping-webhook"));
    });
}

/// Declares the admin paths and the shipping tab of the configuration hub.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
pub fn declare_admin(config: &mut Config) {
    if !config.section::<CoreConfig>().routes_enabled {
        return;
    }
    let slots = admin_slots(config);
    slots.routes(admin_shipment::ADMIN_PATHS);
    slots.config_tab(admin_settings::tab());
}

/// Mounts the admin routes behind the admin fence.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub fn mount_admin(app: &mut Registrar) {
    let enabled = app.config().section::<CoreConfig>().routes_enabled;
    gp247_core::admin_shell::infrastructure::routes::mount_admin(
        app,
        enabled,
        |_| {},
        |route| {
            route.get("/config/shipping", admin_settings::show);
            route.post("/config/shipping", admin_settings::update);
            route.get("/order/shipment/{id}", admin_shipment::show);
            route.post("/order/shipment/{id}/create", admin_shipment::create);
            route.post("/order/shipment/{id}/cancel", admin_shipment::cancel);
            // WHY: these call the carrier; a stuck button must not burn its API quota or trip the circuit breaker.
            route
                .post("/order/shipment/{id}/sync", admin_shipment::refresh)
                .middleware(Throttle::per_minute(CARRIER_CALLS_PER_MINUTE).bucket("shipping-admin-carrier"));
            route
                .get("/order/shipment/{id}/document/{kind}", admin_shipment::download)
                .middleware(Throttle::per_minute(CARRIER_CALLS_PER_MINUTE).bucket("shipping-admin-carrier"));
        },
    );
}
