//! Admin routes, path patterns and menu of the front CMS (ADR-front-admin-admin-plugin-registration, Logical
//! Design §5): the S-Cart PHP admin paths, mounted behind the core admin fence and declared to the registry so
//! permissions written for PHP (`http_uri`) apply unchanged.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-006
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-002
// @aidlc-story US-FADM-003
// @aidlc-story US-FADM-004
// @aidlc-story US-FADM-template-customize-entry
// @aidlc-adr ADR-front-admin-admin-plugin-registration

use gp247_core::admin_shell::application::registry::admin_slots;
use gp247_core::admin_shell::domain::media_library::MediaCategory;
use gp247_core::admin_shell::domain::registry::MenuItem;
use gp247_core::admin_shell::domain::route_rule::{PickerDisplay, RouteRule};
use gp247_core::admin_shell::infrastructure::routes::{mount_admin, own_password_throttle};
use laravel::config::Config;
use laravel::container::Registrar;
use laravel::routing::Router;

use super::handlers::{banner_types, banners, layout_blocks, link_groups, links, pages, themes};
use crate::front_admin::application::media::{BANNER, PAGE};

/// Admin path patterns of the front CMS screens.
pub const CONTENT_PATHS: [&str; 12] = [
    "banner",
    "banner/*",
    "banner_type",
    "banner_type/*",
    "page",
    "page/*",
    "link",
    "link/*",
    "link_group",
    "link_group/*",
    "layout_block",
    "layout_block/*",
];

/// Admin path patterns of the theme screens (administrators only).
pub const THEME_PATHS: [&str; 2] = ["theme", "theme/*"];

/// Menu group of the extension manager (core), where the customize-theme entry goes.
const EXTENSION_GROUP: &str = "extension";

/// Menu group of the front CMS (S-Cart PHP `ADMIN_CONTENT`).
pub const MENU_GROUP: &str = "content";

/// Declares the CMS paths and menu to the admin registry.
///
/// AI-DLC: unit front-admin · story US-FADM-006
pub fn declare(config: &mut Config) {
    let slots = admin_slots(config);
    slots.routes(CONTENT_PATHS);
    slots
        .media_category(MediaCategory::images(BANNER, "admin.menu_titles.banner").order(50))
        .media_category(MediaCategory::images(PAGE, "admin.menu_titles.page_manager").order(60));
    // WHY: as in S-Cart PHP, no permission opens the theme screens; only administrators (picker hides them).
    for pattern in THEME_PATHS {
        slots.route(
            RouteRule::new(pattern)
                .administrator_only()
                .picker(PickerDisplay::Hidden),
        );
    }
    for item in menu() {
        slots.menu(item);
    }
}

/// CMS menu: one group with a link per screen; banner types and link groups open from their parent screen.
fn menu() -> Vec<MenuItem> {
    let link = |key: &str, label: &str, path: &str, icon: &str, order: i32| {
        MenuItem::link(format!("{MENU_GROUP}.{key}"), label, path)
            .parent(MENU_GROUP)
            .icon(icon)
            .order(order)
    };
    vec![
        MenuItem::group(MENU_GROUP, "admin.menu_titles.ADMIN_CONTENT")
            .icon("file-text")
            .order(150),
        link("page", "admin.menu_titles.page_manager", "page", "file", 10),
        link("banner", "admin.menu_titles.banner", "banner", "image", 20),
        link("link", "admin.menu_titles.link_block", "link", "link", 30),
        link(
            "layout_block",
            "admin.menu_titles.layout_block",
            "layout_block",
            "layout",
            40,
        ),
        // WHY: as in S-Cart PHP, the single customize entry sits in the Extension group of the extension manager,
        // right below its extension list (ADR-front-admin-admin-plugin-registration §2).
        MenuItem::link("extension.theme", "admin.menu_titles.template_customize", "theme")
            .parent(EXTENSION_GROUP)
            .icon("palette")
            .order(15),
    ]
}

/// Mounts the CMS screens under the admin prefix, or nothing when `enabled` is false.
///
/// AI-DLC: unit front-admin · story US-FADM-006
pub fn mount(app: &mut Registrar, enabled: bool) {
    mount_admin(app, enabled, |_| {}, admin_routes);
}

/// Screens of a signed-in administrator.
fn admin_routes(route: &mut Router) {
    route.get("/banner", banners::index);
    route.post("/banner", banners::store);
    route.post("/banner/delete", banners::destroy);
    route.post("/banner/{id}", banners::update);
    route.get("/banner_type", banner_types::index);
    route.post("/banner_type", banner_types::store);
    route.post("/banner_type/delete", banner_types::destroy);
    route.post("/banner_type/{id}", banner_types::update);
    route.get("/page", pages::index);
    route.post("/page", pages::store);
    route.post("/page/delete", pages::destroy);
    route.post("/page/{id}", pages::update);
    route.post("/page/{id}/duplicate", pages::duplicate);
    route.get("/link", links::index);
    route.post("/link", links::store);
    route.post("/link/delete", links::destroy);
    route.post("/link/{id}", links::update);
    route.get("/link_group", link_groups::index);
    route.post("/link_group", link_groups::store);
    route.post("/link_group/delete", link_groups::destroy);
    route.post("/link_group/{id}", link_groups::update);
    route.get("/layout_block", layout_blocks::index);
    route.post("/layout_block", layout_blocks::store);
    route.post("/layout_block/delete", layout_blocks::destroy);
    route.post("/layout_block/{id}", layout_blocks::update);
    // WHY routes of their own: only raw HTML asks for the password, and moving blocks around must not use up its tries.
    route
        .post("/layout_block/html", layout_blocks::store_html)
        .middleware(own_password_throttle());
    route
        .post("/layout_block/{id}/html", layout_blocks::update_html)
        .middleware(own_password_throttle());
    route.get("/theme", themes::index);
    route.post("/theme/{key}/use", themes::use_template);
    route.get("/theme/{key}", themes::edit);
    route.post("/theme/{key}", themes::update);
}
