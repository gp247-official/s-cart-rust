//! Admin routes of `plugin-manager`: the extension screens (administrators only, by route rule) and the
//! configuration form of each declarative plugin.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-001
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events

use laravel::container::Registrar;
use laravel::http::middleware::LimitUploads;
use laravel::routing::Router;

use super::handlers::{extensions, keys, online, plugin_config, services};
use super::webhook;
use crate::admin_shell::infrastructure::routes::{mount_admin, own_password_throttle};
use crate::plugin_manager::application::config::PluginManagerConfig;

/// Mounts the routes under the admin prefix, or nothing when `enabled` is false; uploads may weigh `upload_mb`.
///
/// AI-DLC: unit plugin-manager · story US-PLG-001
pub fn mount(app: &mut Registrar, enabled: bool, upload_mb: u64) {
    mount_admin(app, enabled, |_| {}, move |route| admin_routes(route, upload_mb));
    if enabled {
        // WHY outside the web group: services have no session or CSRF token; the `v1` signature replaces both.
        let per_minute = app.config().section::<PluginManagerConfig>().webhook_rate_per_minute;
        app.routing().routes(move |route| webhook::routes(route, per_minute));
    }
}

/// Screens of a signed-in administrator.
fn admin_routes(route: &mut Router, upload_mb: u64) {
    route.get("/extension", extensions::index);
    // WHY one megabyte more: the multipart envelope around the file counts toward the limit.
    route
        .post("/extension/upload", extensions::upload)
        .middleware(LimitUploads::megabytes(
            usize::try_from(upload_mb.saturating_add(1)).unwrap_or(usize::MAX),
        ));
    route.get("/extension/keys", keys::index);
    route
        .post("/extension/keys", keys::store)
        .middleware(own_password_throttle());
    route.post("/extension/keys/revoke", keys::revoke);
    route
        .post("/extension/services", services::register)
        .middleware(own_password_throttle());
    // WHY: static, so they win over the `{action}` parameter; both ask for the administrator's password.
    route
        .post("/extension/services/{key}/secret", services::change_secret)
        .middleware(own_password_throttle());
    route
        .post("/extension/services/{key}/endpoint", services::change_endpoint)
        .middleware(own_password_throttle());
    route.post("/extension/services/{key}/{action}", services::act);
    route.post("/extension/license/{type}/{key}", services::license);
    route.post("/extension/updates", services::check_updates);
    route.get("/extension/online", online::index);
    route.post("/extension/online/{action}", online::connection);
    route.post("/extension/online/{type}/{key}/{action}", online::install);
    route.get("/extension/{type}/{key}/review", extensions::review);
    route.post("/extension/{type}/{key}/{action}", extensions::act);
    route.get("/ext/{key}/config", plugin_config::show);
    route.post("/ext/{key}/config", plugin_config::update);
}
