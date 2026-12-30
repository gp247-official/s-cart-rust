//! Admin routes, path patterns and menu of the SEO screens (S-Cart PHP paths `seo_meta`, `seo_sitemap`,
//! `seo_redirect`, `seo_not_found`, `seo_audit`, so permissions written for PHP apply unchanged), mounted behind
//! the core admin fence (ADR-seo-admin-panel-integration).
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-006
// @aidlc-story US-SEO-not-found-log
// @aidlc-story US-SEO-audit
// @aidlc-adr ADR-seo-admin-panel-integration

use gp247_core::admin_shell::application::registry::admin_slots;
use gp247_core::admin_shell::domain::registry::MenuItem;
use gp247_core::admin_shell::infrastructure::routes::mount_admin;
use laravel::config::Config;
use laravel::container::Registrar;
use laravel::routing::Router;

use super::handlers::{admin_audit, admin_redirects, admin_settings};

/// Admin path patterns of the SEO screens.
pub const SEO_PATHS: [&str; 10] = [
    "seo_meta",
    "seo_meta/*",
    "seo_sitemap",
    "seo_sitemap/*",
    "seo_redirect",
    "seo_redirect/*",
    "seo_not_found",
    "seo_not_found/*",
    "seo_audit",
    "seo_audit/*",
];

/// Menu group of the SEO screens (S-Cart PHP `ADMIN_SEO`).
pub const MENU_GROUP: &str = "seo";

/// Declares the SEO paths and menu to the admin registry.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn declare(config: &mut Config) {
    let slots = admin_slots(config);
    slots.routes(SEO_PATHS);
    let link = |key: &str, label: &str, path: &str, icon: &str, order: i32| {
        MenuItem::link(format!("{MENU_GROUP}.{key}"), label, path)
            .parent(MENU_GROUP)
            .icon(icon)
            .order(order)
    };
    for item in [
        MenuItem::group(MENU_GROUP, "admin.menu_titles.ADMIN_SEO")
            .icon("search")
            .order(160),
        link("meta", "admin.menu_titles.seo_meta_settings", "seo_meta", "tag", 10),
        link(
            "sitemap",
            "admin.menu_titles.seo_sitemap_settings",
            "seo_sitemap",
            "map",
            20,
        ),
        link(
            "redirect",
            "admin.menu_titles.seo_redirect_settings",
            "seo_redirect",
            "corner-up-right",
            30,
        ),
        link(
            "not_found",
            "admin.menu_titles.seo_not_found",
            "seo_not_found",
            "unlink",
            40,
        ),
        link(
            "audit",
            "admin.menu_titles.seo_audit",
            "seo_audit",
            "clipboard-check",
            50,
        ),
    ] {
        slots.menu(item);
    }
}

/// Mounts the SEO screens under the admin prefix, or nothing when `enabled` is false.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn mount(app: &mut Registrar, enabled: bool) {
    mount_admin(app, enabled, |_| {}, admin_routes);
}

/// Screens of a signed-in administrator.
fn admin_routes(route: &mut Router) {
    route.get("/seo_meta", admin_settings::meta);
    route.post("/seo_meta", admin_settings::save_meta);
    route.post("/seo_meta/indexnow", admin_settings::save_indexnow);
    route.get("/seo_sitemap", admin_settings::sitemap_settings);
    route.post("/seo_sitemap", admin_settings::save_sitemap);
    route.post("/seo_sitemap/rebuild", admin_settings::rebuild_sitemap);
    route.get("/seo_redirect", admin_redirects::redirects_index);
    route.post("/seo_redirect", admin_redirects::redirects_store);
    route.post("/seo_redirect/delete", admin_redirects::redirects_destroy);
    route.post("/seo_redirect/auto", admin_redirects::redirects_auto);
    route.post("/seo_redirect/{id}", admin_redirects::redirects_update);
    route.get("/seo_not_found", admin_redirects::not_found_index);
    route.post("/seo_not_found/switch", admin_redirects::not_found_switch);
    route.post("/seo_not_found/delete", admin_redirects::not_found_destroy);
    route.get("/seo_audit", admin_audit::index);
    route.post("/seo_audit/run", admin_audit::run);
    route.post("/seo_audit/clean", admin_audit::clean);
}
