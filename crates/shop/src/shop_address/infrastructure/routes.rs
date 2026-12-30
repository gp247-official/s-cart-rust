//! Routes of the address Unit: the read-only data endpoints on the storefront (rate limited per client).
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-data-endpoints

use laravel::http::middleware::Throttle;
use laravel::routing::Router;

use super::endpoints;

/// Requests per minute and client for field definitions and option lists.
pub const READ_PER_MINUTE: u32 = 60;

/// Requests per minute and client for postcode lookups.
pub const LOOKUP_PER_MINUTE: u32 = 20;

/// Storefront routes under the shop prefix.
///
/// AI-DLC: unit shop-address · story US-shop-address-data-endpoints
pub fn web(route: &mut Router) {
    route
        .get("/address/schema", endpoints::schema)
        .middleware(Throttle::per_minute(READ_PER_MINUTE).bucket("address-read"));
    route
        .get("/address/options", endpoints::options)
        .middleware(Throttle::per_minute(READ_PER_MINUTE).bucket("address-read"));
    route
        .get("/address/lookup", endpoints::lookup)
        .middleware(Throttle::per_minute(LOOKUP_PER_MINUTE).bucket("address-lookup"));
}

/// Admin path patterns of the Unit (the S-Cart PHP path, so permissions written for PHP apply unchanged).
pub const ADMIN_PATHS: [&str; 2] = ["address_mapping", "address_mapping/*"];

/// Menu group of the shop settings (S-Cart PHP `ADMIN_SHOP_SETTING`); the shop configuration screens join it.
pub const SETTING_GROUP: &str = "shop_setting";

/// Declares the admin paths and the menu entries of the Unit.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub fn declare_admin(config: &mut laravel::config::Config) {
    use gp247_core::admin_shell::application::registry::admin_slots;
    use gp247_core::admin_shell::domain::registry::MenuItem;

    let slots = admin_slots(config);
    slots.routes(ADMIN_PATHS);
    // WHY: address fields on admin screens (mapping, order shipment panel) read S-Cart's `customer.*` labels.
    slots.translation_prefix("customer.");
    slots.menu(
        MenuItem::group(SETTING_GROUP, "admin.menu_titles.ADMIN_SHOP_SETTING")
            .icon("settings")
            .order(300),
    );
    slots.menu(
        MenuItem::link(
            format!("{SETTING_GROUP}.address_mapping"),
            "admin.menu_titles.address_mapping",
            "address_mapping",
        )
        .parent(SETTING_GROUP)
        .icon("map-pin")
        .order(30),
    );
}

/// Mounts the admin routes behind the admin fence.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub fn mount_admin(app: &mut laravel::container::Registrar, enabled: bool) {
    gp247_core::admin_shell::infrastructure::routes::mount_admin(
        app,
        enabled,
        |_| {},
        |route| {
            route.get("/address_mapping", super::admin::index);
            route.post("/address_mapping", super::admin::save);
            route.post("/address_mapping/reset", super::admin::reset);
        },
    );
}
