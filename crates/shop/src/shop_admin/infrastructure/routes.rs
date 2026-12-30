//! Admin routes, path patterns and menu of the shop catalog (ADR-shop-admin-catalog-screen-composition decision 1):
//! the S-Cart PHP admin paths, mounted behind the core admin fence and declared to the registry so permissions
//! written for PHP (`http_uri`) apply unchanged.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-007
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

use gp247_core::admin_shell::application::registry::admin_slots;
use gp247_core::admin_shell::domain::media_library::MediaCategory;
use gp247_core::admin_shell::domain::registry::MenuItem;
use gp247_core::admin_shell::infrastructure::routes::mount_admin;
use laravel::config::Config;
use laravel::container::Registrar;
use laravel::routing::Router;

use gp247_core::admin_shell::domain::route_rule::{PickerDisplay, RouteRule};

use super::handlers::{
    attribute_group, brand, category, order, order_edit, order_money, order_status_catalog, product, product_form,
    product_tag, search_settings, supplier,
};

/// Admin path patterns of the catalog screens.
pub const CATALOG_PATHS: [&str; 12] = [
    "product",
    "product/*",
    "category",
    "category/*",
    "brand",
    "brand/*",
    "supplier",
    "supplier/*",
    "attribute_group",
    "attribute_group/*",
    "product_tag",
    "product_tag/*",
];

/// Menu group of the catalog (S-Cart PHP `ADMIN_SHOP_CATALOG`).
pub const MENU_GROUP: &str = "shop_catalog";

/// Folders of the shop's pictures in the media library (names of S-Cart PHP's file manager).
fn media_categories() -> [MediaCategory; 5] {
    [
        MediaCategory::images("product", "admin.menu_titles.product").order(100),
        MediaCategory::images("category", "admin.menu_titles.category").order(110),
        MediaCategory::images("brand", "admin.menu_titles.brand").order(120),
        MediaCategory::images("supplier", "admin.menu_titles.supplier").order(130),
        MediaCategory::images("customer", "admin.menu_titles.customer").order(140),
    ]
}

/// Declares the catalog paths and menu to the admin registry.
///
/// AI-DLC: unit shop-admin · story US-SADM-007
pub fn declare(config: &mut Config) {
    let slots = admin_slots(config);
    slots.routes(CATALOG_PATHS);
    // WHY: the product screens read S-Cart's `product.*` labels.
    slots.translation_prefix("product.");
    for category in media_categories() {
        slots.media_category(category);
    }
    for item in menu() {
        slots.menu(item);
    }
    // WHY: as in S-Cart PHP the search index screen is for the root administrator only (no permission opens it).
    for pattern in SEARCH_PATHS {
        slots.route(
            RouteRule::new(pattern)
                .administrator_only()
                .picker(PickerDisplay::Hidden),
        );
    }
    slots.menu(
        MenuItem::link(
            format!(
                "{}.search_index",
                crate::shop_address::infrastructure::routes::SETTING_GROUP
            ),
            "admin.menu_titles.search_index",
            "shop_search",
        )
        .parent(crate::shop_address::infrastructure::routes::SETTING_GROUP)
        .icon("search")
        .order(40),
    );
}

/// Admin path patterns of the order screens (S-Cart PHP paths, so `admin_order` permissions apply).
pub const ORDER_PATHS: [&str; 8] = [
    "order",
    "order/*",
    "order_status",
    "order_status/*",
    "payment_status",
    "payment_status/*",
    "shipping_status",
    "shipping_status/*",
];

/// Menu group of the orders (S-Cart PHP `ADMIN_SHOP_ORDER`).
pub const ORDER_MENU_GROUP: &str = "shop_order";

/// Declares the order paths and menu to the admin registry.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub fn declare_orders(config: &mut Config) {
    let slots = admin_slots(config);
    slots.routes(ORDER_PATHS);
    // WHY: the order screens read S-Cart's `order.*` labels.
    slots.translation_prefix("order.");
    slots.menu(
        MenuItem::group(ORDER_MENU_GROUP, "admin.menu_titles.ADMIN_SHOP_ORDER")
            .icon("shopping-cart")
            .order(100),
    );
    slots.menu(
        MenuItem::link(format!("{ORDER_MENU_GROUP}.order"), "admin.menu_titles.order", "order")
            .parent(ORDER_MENU_GROUP)
            .icon("receipt")
            .order(5),
    );
    for (key, path, order) in [
        ("order_status", "order_status", 10),
        ("payment_status", "payment_status", 20),
        ("shipping_status", "shipping_status", 30),
    ] {
        slots.menu(
            MenuItem::link(
                format!("{ORDER_MENU_GROUP}.{key}"),
                format!("admin.menu_titles.{key}"),
                path,
            )
            .parent(ORDER_MENU_GROUP)
            .icon("list")
            .order(order),
        );
    }
}

/// Order screens of a signed-in administrator.
fn order_routes(route: &mut Router) {
    route.get("/order", order::index);
    route.get("/order/create", order_edit::create);
    route.post("/order/create", order_edit::store);
    route.get("/order/product_search", order_edit::product_search);
    route.get("/order/invoice", order_status_catalog::invoice);
    route.get("/order_status", order_status_catalog::order_statuses);
    route.post("/order_status", order_status_catalog::save_order_status);
    route.get("/payment_status", order_status_catalog::payment_statuses);
    route.post("/payment_status", order_status_catalog::save_payment_status);
    route.get("/shipping_status", order_status_catalog::shipping_statuses);
    route.post("/shipping_status", order_status_catalog::save_shipping_status);
    route.get("/order/customer_search", order_edit::customer_search);
    route.get("/order/user_info", order_edit::user_info);
    route.get("/order/detail/{id}", order::show);
    route.post("/order/detail/{id}/info", order_edit::info);
    route.post("/order/detail/{id}/total", order_edit::total);
    route.post("/order/detail/{id}/item", order_edit::item);
    route.post("/order/detail/{id}/item/{detail}/delete", order_edit::remove_item);
    route.post("/order/detail/{id}/status", order::status);
    route.post("/order/detail/{id}/shipping_status", order::shipping_status);
    route.post("/order/detail/{id}/delete", order::destroy);
    route.post("/order/mail/{id}", order::resend_mail);
    route.post("/order/detail/{id}/payment", order_money::payment);
    route.post("/order/detail/{id}/refund", order_money::refund);
    route.post("/order/detail/{id}/payment_request", order_money::payment_request);
    route.post("/order/detail/{id}/effects/{effect}/retry", order::retry_effect);
}

/// Paths of the product search index screen.
pub const SEARCH_PATHS: [&str; 2] = ["shop_search", "shop_search/*"];

/// Catalog menu: one group with a link per screen.
fn menu() -> Vec<MenuItem> {
    let link = |key: &str, label: &str, path: &str, icon: &str, order: i32| {
        MenuItem::link(format!("{MENU_GROUP}.{key}"), label, path)
            .parent(MENU_GROUP)
            .icon(icon)
            .order(order)
    };
    vec![
        MenuItem::group(MENU_GROUP, "admin.menu_titles.ADMIN_SHOP_CATALOG")
            .icon("package")
            .order(200),
        link("product", "admin.menu_titles.product", "product", "box", 5),
        link("category", "admin.menu_titles.category", "category", "folder", 10),
        link(
            "attribute_group",
            "admin.menu_titles.attribute_group",
            "attribute_group",
            "list",
            20,
        ),
        link("brand", "admin.menu_titles.brand", "brand", "tag", 30),
        link("supplier", "admin.menu_titles.supplier", "supplier", "truck", 40),
        link(
            "product_tag",
            "admin.menu_titles.product_tag",
            "product_tag",
            "hash",
            50,
        ),
    ]
}

/// Mounts the catalog screens under the admin prefix, or nothing when `enabled` is false.
///
/// AI-DLC: unit shop-admin · story US-SADM-007
pub fn mount(app: &mut Registrar, enabled: bool) {
    mount_admin(app, enabled, |_| {}, admin_routes);
    mount_admin(app, enabled, |_| {}, order_routes);
}

/// Screens of a signed-in administrator.
fn admin_routes(route: &mut Router) {
    route.get("/shop_search", search_settings::index);
    route.post("/shop_search/rebuild", search_settings::rebuild);
    route.get("/product", product::index);
    route.get("/product/search", product::search);
    route.get("/product/create", product_form::create);
    route.get("/product/build_create", product_form::create_build);
    route.get("/product/group_create", product_form::create_group);
    route.get("/product/edit/{id}", product_form::edit);
    route.post("/product", product_form::store);
    route.post("/product/delete", product::destroy);
    route.post("/product/duplicate/{id}", product::duplicate);
    route.post("/product/edit/{id}", product_form::update);
    route.get("/category", category::index);
    route.post("/category", category::store);
    route.post("/category/delete", category::destroy);
    route.post("/category/{id}", category::update);
    route.get("/brand", brand::index);
    route.post("/brand", brand::store);
    route.post("/brand/delete", brand::destroy);
    route.post("/brand/{id}", brand::update);
    route.get("/supplier", supplier::index);
    route.post("/supplier", supplier::store);
    route.post("/supplier/delete", supplier::destroy);
    route.post("/supplier/{id}", supplier::update);
    route.get("/attribute_group", attribute_group::index);
    route.post("/attribute_group", attribute_group::store);
    route.post("/attribute_group/delete", attribute_group::destroy);
    route.post("/attribute_group/{id}", attribute_group::update);
    route.get("/product_tag", product_tag::index);
    route.post("/product_tag", product_tag::store);
    route.post("/product_tag/delete", product_tag::destroy);
    route.post("/product_tag/{id}", product_tag::update);
}
