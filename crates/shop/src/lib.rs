//! GP247 shop: catalog, cart, orders, currencies and checkout capabilities.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-developer-route-override
// @aidlc-story US-CMP-jpy-default-currency
// @aidlc-story US-admin-shell-server-info-gp247-versions

pub mod api_admin_write;
pub mod api_commerce;
pub mod compat_foundation;
pub mod install;
pub mod payment_request;
pub mod seo;
pub mod shop_address;
pub mod shop_admin;
pub mod shop_shipping;

/// Public contract of shipping providers (stable path for provider crates).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub mod shipping {
    pub use crate::shop_shipping::contract::*;
}
pub mod storefront;

/// Public contract of address providers (stable path for provider crates).
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
pub mod address {
    pub use crate::shop_address::contract::*;
}

/// Public contract of payment requests for gateways and purpose owners (ADR-payment-request-gateway-capability).
pub mod payment {
    pub use crate::payment_request::contract::*;
}

use gp247_core::admin_shell::admin_slots;
use gp247_core::admin_shell::domain::server_info::Gp247Package;
use gp247_core::compat_foundation::infrastructure::routes::mount_web;
use laravel::config::{Config, Env, Section};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::routing::Router;

/// Release number this crate was built at (`CARGO_PKG_VERSION`), as declared to the admin registry.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-server-info-gp247-versions
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

laravel::db::migrations!(fn migrations = "database/migrations");

/// Configuration of `gp247-shop`, read from the application environment.
///
/// AI-DLC: unit compat-foundation · story US-CMP-developer-route-override
#[derive(Debug, Clone, Section)]
pub struct ShopConfig {
    /// URL prefix of this crate's routes (`""` = site root).
    #[env("GP247_SHOP_PREFIX", default = "")]
    pub route_prefix: String,
    /// Whether this crate registers its routes at all.
    #[env("GP247_SHOP_ROUTES", default = true)]
    pub routes_enabled: bool,
    /// Time limit of one address provider call, in milliseconds (ADR-shop-address-provider-fault-isolation).
    #[env("GP247_ADDRESS_PROVIDER_TIMEOUT_MS", default = 3000)]
    pub address_provider_timeout_ms: u64,
    /// Lifetime of cached address option lists, in seconds.
    #[env("GP247_ADDRESS_CACHE_TTL", default = 86400)]
    pub address_cache_ttl_secs: u64,
    /// Time limit of one shipping quote call, in milliseconds (ADR-shop-shipping-rate-quote-and-snapshot).
    #[env("GP247_SHIPPING_PROVIDER_TIMEOUT_MS", default = 5000)]
    pub shipping_provider_timeout_ms: u64,
    /// Time limit of one shipment booking call, in milliseconds.
    #[env("GP247_SHIPPING_BOOKING_TIMEOUT_MS", default = 15000)]
    pub shipping_booking_timeout_ms: u64,
    /// Path of the carrier webhook route, under the site root (`/{prefix}/{key}`).
    #[env("GP247_SHIPPING_WEBHOOK_PREFIX", default = "shipping/webhook")]
    pub shipping_webhook_prefix: String,
    /// Carrier webhook calls accepted per minute and client.
    #[env("GP247_SHIPPING_WEBHOOK_PER_MINUTE", default = 120)]
    pub shipping_webhook_per_minute: u32,
    /// Payment methods collected on delivery, comma separated.
    #[env("GP247_SHIPPING_COD_METHODS", default = "CashPayment")]
    pub shipping_cod_methods: String,
    /// Addresses of applications a payer may be sent to after the gateway, comma separated.
    #[env("GP247_PAYMENT_RETURN_URLS", default = "")]
    pub payment_return_urls: String,
    /// Times a minute one shopper may read or change a cart through the API.
    #[env("GP247_API_CART_THROTTLE", default = 60)]
    pub api_cart_throttle: u32,
    /// Times a minute one customer, or the network of guests, may order through the API.
    #[env("GP247_API_CHECKOUT_THROTTLE", default = 10)]
    pub api_checkout_throttle: u32,
}

/// Routes of this crate (address endpoints, storefront catalog and cart; checkout and customer pages come with their
/// own bolts), mounted under `GP247_SHOP_PREFIX`.
pub fn routes(route: &mut Router) {
    shop_address::infrastructure::routes::web(route);
    payment_request::infrastructure::routes::web(route);
    storefront::infrastructure::routes::web(route);
}

/// Entry point that wires `gp247-shop` into an application.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-framework-adapter-layer
pub struct ShopServiceProvider;

impl ServiceProvider for ShopServiceProvider {
    /// Registers the configuration sections declared in this crate and declares its version to the admin registry
    /// (Server info, `gp247:info`, `gp247:doctor`).
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
        admin_slots(config).package(Gp247Package::new(env!("CARGO_PKG_NAME"), VERSION));
        shop_admin::infrastructure::provider::config(config);
        shop_address::infrastructure::provider::config(config);
        shop_shipping::infrastructure::provider::config(config);
        payment_request::infrastructure::provider::config(config);
        storefront::infrastructure::provider::config(config);
        api_commerce::infrastructure::provider::config(config);
        seo::registrations::declare(config);
        install::declare(config);
    }

    /// Registers services, migrations and routes of this crate.
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.discover(env!("CARGO_CRATE_NAME"));
        // WHY: one view and asset namespace for the whole crate (`shop::…`, `/vendor/shop/…`); every Unit adds files.
        app.views().namespace("shop", laravel::embed!("resources/views"));
        app.routing().assets("shop", laravel::embed!("public"));
        let config = app.config().section::<ShopConfig>().clone();
        mount_web(app, &config.route_prefix, config.routes_enabled, routes);
        shop_admin::infrastructure::provider::register(app);
        shop_address::infrastructure::provider::register(app);
        shop_shipping::infrastructure::provider::register(app);
        payment_request::infrastructure::provider::register(app);
        if config.routes_enabled {
            compat_foundation::infrastructure::api::register(app);
            api_commerce::infrastructure::provider::routes(app);
            api_admin_write::infrastructure::provider::routes(app);
        }
        storefront::infrastructure::unpaid_jobs::register(app);
        api_commerce::infrastructure::provider::schedule(app);
        storefront::infrastructure::search_command::register(app);
    }
}
