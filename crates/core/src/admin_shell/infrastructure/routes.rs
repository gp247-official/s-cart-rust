//! Admin routes of the core, mounted under `GP247_ADMIN_PREFIX` (ADR-compat-foundation-package-route-config),
//! the path patterns they declare to the slot registry (ADR-admin-shell-admin-authentication, decision 6) and
//! [`mount_admin`], which every crate uses for its admin screens.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-007
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-story US-admin-shell-media-manager
// @aidlc-story US-admin-lfm-write-forgery-guard
// @aidlc-adr ADR-admin-shell-admin-authentication

use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::container::Registrar;
use laravel::http::middleware::{LimitUploads, Throttle, Timeout};
use laravel::prelude::*;
use laravel::routing::Router;

use super::handlers::{
    auth, cache_config, config, custom_config, custom_field, dashboard, i18n, locale, login_failure, mail_test, media,
    notice, operation_log, password_policy, server_info, store_info, system_alerts,
};
use super::middleware::{admin_authorize, admin_store_scope, require_password_change};
use super::notice_listeners::note_author;
use super::own_password_limit::OwnPasswordLimit;
use super::proxy_observation::observe_proxy;
use super::record_operation::{note_uploads, record_operation};
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::{mount_prefixed, normalize_prefix};

/// Paths of the core's admin screens, relative to the admin prefix.
pub const ADMIN_PATHS: [&str; 14] = [
    "",
    "cache_config",
    "cache_config/*",
    "config",
    "config/*",
    "custom_field",
    "custom_field/*",
    "log",
    "log/*",
    "password_policy",
    "password_policy/*",
    "server_info",
    "uploads",
    "uploads/*",
];
/// Paths of the screens only administrators may open, whatever permission somebody else holds. The mail settings are among
/// them: whoever chooses the mail server reads the password reset links of everybody.
pub const ADMINISTRATOR_PATHS: [&str; 5] = [
    "config/email",
    "config/email/*",
    "login_failures",
    "system_alerts",
    "system_alerts/*",
];
/// Paths every signed-in administrator may open whatever their permissions (their own password, their own notices).
pub const ALWAYS_ALLOWED_PATHS: [&str; 3] = ["auth/change-password", "notice", "notice/*"];
/// Paths a guest may open (sign-in screens, the dictionary and the language switch) and logout.
pub const PUBLIC_PATHS: [&str; 7] = [
    "auth/login",
    "auth/forgot",
    "auth/reset",
    "auth/reset/*",
    "auth/logout",
    "i18n/*",
    "locale",
];
/// Largest upload form, in megabytes: a file of the largest size and the multipart envelope around it.
const UPLOAD_MB: usize = 26;
/// Files an administrator may upload per minute.
const UPLOADS_PER_MINUTE: u32 = 300;
/// Password reset requests a client may send per minute (per IP for guests, per administrator once signed in).
const PASSWORD_REQUESTS_PER_MINUTE: u32 = 6;

/// Mounts a crate's admin routes under the admin prefix, or nothing when `enabled` is false.
///
/// - `guest` routes need no sign-in; each of their paths must be declared public, or it answers `403`.
/// - `admin` routes always run `Authenticate`, the operation log, the registry authorization, the forced password
///   change and the admin store scope, in that order, so a crate cannot forget to protect a screen or to record a write.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
pub fn mount_admin(
    app: &mut Registrar,
    enabled: bool,
    guest: impl FnOnce(&mut Router) + 'static,
    admin: impl FnOnce(&mut Router) + 'static,
) {
    if !enabled {
        return;
    }
    let prefix = normalize_prefix(&app.config().section::<CoreConfig>().admin_prefix);
    mount_prefixed(app, prefix, move |route| {
        route.middleware(admin_authorize).group(guest);
        route
            .middleware(Authenticate)
            .middleware(record_operation)
            .middleware(admin_authorize)
            .middleware(note_author)
            .middleware(require_password_change)
            .middleware(admin_store_scope)
            .middleware(note_uploads)
            .middleware(observe_proxy)
            .group(admin);
    });
}

/// Mounts the core's admin routes.
///
/// AI-DLC: unit admin-shell · story US-AUI-007
pub fn mount(app: &mut Registrar, enabled: bool) {
    mount_admin(app, enabled, guest_routes, admin_routes);
}

/// Sign-in screens and the dictionary of the admin client.
fn guest_routes(route: &mut Router) {
    let password_throttle = || Throttle::per_minute(PASSWORD_REQUESTS_PER_MINUTE).bucket("gp247-admin-password");
    route.get("/i18n/{locale}/{version}", i18n::show);
    route.post("/locale", locale::update);
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/auth/login", auth::show_login);
        route.post("/auth/login", auth::login);
        route.get("/auth/forgot", auth::show_forgot_password);
        route
            .post("/auth/forgot", auth::send_reset_link)
            .middleware(password_throttle());
        route.get("/auth/reset/{token}", auth::show_reset_password);
        route
            .post("/auth/reset", auth::reset_password)
            .middleware(password_throttle());
    });
}

/// Limit of a form that asks a signed-in administrator for their own password. Every such form uses this one, so guessing
/// the password from a stolen session gets the same few tries however many forms ask for it.
///
/// AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
pub fn own_password_throttle() -> OwnPasswordLimit {
    OwnPasswordLimit::new(Throttle::per_minute(PASSWORD_REQUESTS_PER_MINUTE).bucket("gp247-admin-change-password"))
}

/// Screens of a signed-in administrator.
fn admin_routes(route: &mut Router) {
    route.post("/auth/logout", auth::logout);
    route.get("/auth/change-password", auth::show_change_password);
    route
        .post("/auth/change-password", auth::change_password)
        .middleware(own_password_throttle());
    route.get("/", dashboard::show);
    route.get("/password_policy", password_policy::show);
    route.post("/password_policy/{audience}", password_policy::update);
    route.get("/server_info", server_info::show);
    store_info::routes(route);
    route.get("/config", config::hub);
    // WHY: the custom config routes are static, so they win over the `{form}` parameter of the generic forms.
    route.get("/config/custom", custom_config::index);
    route.post("/config/custom", custom_config::store);
    route.post("/config/custom/delete", custom_config::destroy);
    route.post("/config/custom/{id}", custom_config::update);
    route.get("/custom_field", custom_field::index);
    route.post("/custom_field", custom_field::store);
    route.post("/custom_field/delete", custom_field::destroy);
    route.post("/custom_field/{id}", custom_field::update);
    // WHY: static, so they win over the `{form}` parameter; saving the mail settings asks for the password.
    route
        .post("/config/email", config::update_mail)
        .middleware(own_password_throttle());
    route.post("/config/email/test", mail_test::send);
    media_routes(route);
    route.get("/system_alerts", system_alerts::index);
    route.post("/system_alerts/recheck", system_alerts::refresh);
    route.get("/cache_config", cache_config::index);
    route.post("/cache_config/run", cache_config::run);
    route.get("/notice", notice::index);
    route.get("/notice/latest", notice::latest);
    route.get("/notice/stream", notice::stream);
    route.post("/notice/read", notice::read);
    route.post("/notice/delete", notice::destroy);
    route.post("/notice/{id}/open", notice::open);
    route.get("/log", operation_log::index);
    route.post("/log/delete", operation_log::destroy);
    route.get("/login_failures", login_failure::index);
    route.post("/login_failures", login_failure::update);
    route.get("/config/{form}", config::show);
    route.post("/config/{form}", config::update);
}

/// The media library; every write is a `POST`, so the CSRF check covers it.
fn media_routes(route: &mut Router) {
    route.get("/uploads", media::index);
    route.get("/uploads/list", media::list);
    route
        .post("/uploads/file", media::store)
        .middleware(LimitUploads::megabytes(UPLOAD_MB))
        // WHY: the time to receive the file counts, and a slow line needs minutes for the largest one.
        .middleware(Timeout::after(5.minutes()))
        .middleware(Throttle::per_minute(UPLOADS_PER_MINUTE).bucket("gp247-admin-uploads"));
    route.post("/uploads/file/rename", media::rename);
    route.post("/uploads/file/delete", media::destroy);
    route.post("/uploads/folder", media::store_folder);
    route.post("/uploads/folder/delete", media::destroy_folder);
}
