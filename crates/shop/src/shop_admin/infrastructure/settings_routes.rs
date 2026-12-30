//! Admin routes, path patterns and menu of the shop settings, customers and newsletter screens (bolt B8c): the
//! S-Cart PHP admin paths behind the core admin fence, declared to the registry so permissions written for PHP
//! (`http_uri`) apply unchanged. Kept apart from the catalog routes so the order screens can grow beside them.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-SADM-007
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

use gp247_core::admin_shell::application::registry::admin_slots;
use gp247_core::admin_shell::domain::password_policy::PasswordPolicy;
use gp247_core::admin_shell::domain::registry::{ConfigTab, CustomFieldEntity, MenuItem, PasswordAudience};
use gp247_core::admin_shell::infrastructure::routes::mount_admin;
use laravel::config::Config;
use laravel::container::Registrar;
use laravel::routing::Router;

use super::handlers::{currency, customer, shop_config, subscribe, tax};
use crate::shop_address::infrastructure::routes::SETTING_GROUP;
use crate::shop_admin::application::customer::PASSWORD_AUDIENCE;
use crate::shop_admin::application::shop_config::{HUB_TAB, SHOP_CONFIG_PATH};

/// Admin path patterns of the settings screens.
pub const SETTING_PATHS: [&str; 6] = ["currency", "currency/*", "tax", "tax/*", "shop_config", "shop_config/*"];

/// Admin path patterns of the customer and newsletter screens.
pub const CUSTOMER_PATHS: [&str; 4] = ["customer", "customer/*", "subscribe", "subscribe/*"];

/// Shortest and longest customer password until the owner sets a policy (S-Cart PHP `CustomerPasswordPolicy`).
const CUSTOMER_PASSWORD_MIN: u16 = 8;
/// See [`CUSTOMER_PASSWORD_MIN`].
const CUSTOMER_PASSWORD_MAX: u16 = 64;

/// Menu group of customers (S-Cart PHP `ADMIN_SHOP_CUSTOMER`).
pub const CUSTOMER_GROUP: &str = "shop_customer";

/// Declares the paths and menu entries to the admin registry.
///
/// AI-DLC: unit shop-admin · story US-SADM-007
pub fn declare(config: &mut Config) {
    let slots = admin_slots(config);
    slots.routes(SETTING_PATHS);
    slots.routes(CUSTOMER_PATHS);
    let link = |key: &str, label: &str, path: &str, icon: &str, order: i32| {
        MenuItem::link(format!("{SETTING_GROUP}.{key}"), label, path)
            .parent(SETTING_GROUP)
            .icon(icon)
            .order(order)
    };
    slots.menu(link("currency", "admin.menu_titles.currency", "currency", "coins", 10));
    slots.menu(link("tax", "admin.menu_titles.tax", "tax", "percent", 20));
    slots.menu(
        MenuItem::group(CUSTOMER_GROUP, "admin.menu_titles.ADMIN_SHOP_CUSTOMER")
            .icon("users")
            .order(250),
    );
    for (key, label, path, icon, order) in [
        ("customer", "admin.menu_titles.customer", "customer", "user", 10),
        ("subscribe", "admin.menu_titles.subscribe", "subscribe", "mail", 20),
    ] {
        slots.menu(
            MenuItem::link(format!("{CUSTOMER_GROUP}.{key}"), label, path)
                .parent(CUSTOMER_GROUP)
                .icon(icon)
                .order(order),
        );
    }
    // WHY: after the core's three tabs as in S-Cart PHP, before the shipping tab (40).
    slots.config_tab(ConfigTab::new(HUB_TAB, "admin.menu_titles.shop_config", SHOP_CONFIG_PATH).order(35));
}

/// Declares what the shop adds to shared registries whether or not its admin screens are mounted: the password
/// policy of customers (8-64 characters until the owner changes it, as S-Cart PHP) and the entities whose records
/// carry custom fields.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub fn declare_shared(config: &mut Config) {
    let slots = admin_slots(config);
    if let Ok(defaults) = PasswordPolicy::new(CUSTOMER_PASSWORD_MIN, CUSTOMER_PASSWORD_MAX) {
        slots.password_audience(PasswordAudience {
            key: PASSWORD_AUDIENCE.to_string(),
            label: "admin.password_policy.audience_customer".to_string(),
            defaults,
            order: 10,
        });
    }
    slots
        .custom_field_entity(CustomFieldEntity::new(
            crate::shop_admin::application::product::TABLE,
            "admin.custom_field.entity_product",
        ))
        .custom_field_entity(CustomFieldEntity::new(
            crate::shop_admin::application::customer::TABLE,
            "admin.custom_field.entity_customer",
        ));
}

/// Mounts the screens under the admin prefix, or nothing when `enabled` is false.
///
/// AI-DLC: unit shop-admin · story US-SADM-007
pub fn mount(app: &mut Registrar, enabled: bool) {
    mount_admin(app, enabled, |_| {}, admin_routes);
}

/// Screens of a signed-in administrator.
fn admin_routes(route: &mut Router) {
    route.get("/currency", currency::index);
    route.post("/currency", currency::store);
    route.post("/currency/delete", currency::destroy);
    route.post("/currency/rebase", currency::rebase);
    route.post("/currency/{id}", currency::update);
    route.get("/customer", customer::index);
    route.get("/customer/create", customer::create);
    route.get("/customer/edit/{id}", customer::edit);
    route.post("/customer", customer::store);
    route.post("/customer/delete", customer::destroy);
    route.post("/customer/edit/{id}", customer::update);
    route.post("/customer/edit/{id}/address", customer::address_store);
    route.post("/customer/edit/{id}/address/{address}", customer::address_update);
    route.post(
        "/customer/edit/{id}/address/{address}/default",
        customer::address_default,
    );
    route.post(
        "/customer/edit/{id}/address/{address}/delete",
        customer::address_destroy,
    );
    route.get("/subscribe", subscribe::index);
    route.post("/subscribe", subscribe::store);
    route.post("/subscribe/delete", subscribe::destroy);
    route.post("/subscribe/{id}", subscribe::update);
    route.get("/shop_config", shop_config::show);
    route.post("/shop_config/{tab}", shop_config::update);
    route.get("/tax", tax::index);
    route.post("/tax", tax::store);
    route.post("/tax/delete", tax::destroy);
    route.post("/tax/{id}", tax::update);
}
