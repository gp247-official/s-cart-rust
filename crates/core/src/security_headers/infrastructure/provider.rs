//! Wiring of the unit into the core provider: the screen's route rule and menu entry, the doctor checks and the install
//! step (`config` hook); the grants, the global middleware in place of the framework's and the screen's routes
//! (`register` hook).
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-defaults
// @aidlc-story US-security-headers-emergency-off
// @aidlc-story US-security-headers-settings
// @aidlc-adr ADR-security-headers-global-policy-middleware
// @aidlc-adr ADR-security-headers-settings-hsts-kill-switch

use std::sync::Arc;

use laravel::config::Config;
use laravel::container::Registrar;
use laravel::http::middleware::SecurityHeaders;
use laravel::routing::Router;

use super::checks::{SecurityHeadersCheck, SourceMapCheck};
use super::handlers;
use super::install::SecurityHeaderDefaults;
use super::middleware::security_headers;
use crate::CoreConfig;
use crate::admin_shell::admin_slots;
use crate::admin_shell::domain::registry::MenuItem;
use crate::admin_shell::domain::route_rule::RouteRule;
use crate::admin_shell::infrastructure::routes::mount_admin;
use crate::installer_deploy::install_steps;
use crate::security_headers::application::grants::SecurityHeaderGrants;
use crate::system_cli::health_checks;

/// Admin path of the screen, relative to the admin prefix.
pub const SCREEN_PATH: &str = "security_headers";

/// Declares the doctor checks, the install step, and (when the core's routes are on) the administrator-only rule and
/// the menu entry of the screen.
///
/// AI-DLC: unit security-headers · story US-security-headers-settings
pub fn configure(config: &mut Config) {
    health_checks(config)
        .add(Arc::new(SecurityHeadersCheck))
        .add(Arc::new(SourceMapCheck));
    install_steps(config).add(Arc::new(SecurityHeaderDefaults));
    if !config.section::<CoreConfig>().routes_enabled {
        return;
    }
    // WHY administrators only: a wrong header can stop every store from being shown or embedded (S-Cart PHP
    // `administratorOnly()`).
    admin_slots(config)
        .route(RouteRule::new(SCREEN_PATH).administrator_only())
        .route(RouteRule::new(format!("{SCREEN_PATH}/*")).administrator_only())
        .menu(
            MenuItem::link(
                "security.security_headers",
                "admin.menu_titles.security_headers",
                SCREEN_PATH,
            )
            .parent("system")
            .icon("shield")
            .order(55),
        );
}

/// Locks the grants and replaces the framework's security headers with the core's, unless the emergency switch is
/// set; then mounts the screen. Call it after every other global middleware of the core is in place, so this one runs
/// outside them. A provider registered after the core that `prepend`s a global middleware sits outside this one, and the
/// responses that middleware answers itself miss the headers: crates should `append` (the SEO crate does).
///
/// AI-DLC: unit security-headers · story US-security-headers-emergency-off
pub fn register(app: &mut Registrar) {
    let grants = SecurityHeaderGrants::lock(app.config());
    app.instance(grants);
    let config = app.config().section::<CoreConfig>().clone();
    let middleware = app.middleware();
    // WHY always removed: with both in place, switching a header off on the screen would change nothing.
    middleware.remove::<SecurityHeaders>();
    if config.security_headers {
        middleware.prepend(security_headers);
    } else {
        tracing::warn!("GP247_SECURITY_HEADERS=0: the application sends no security header");
    }
    mount_admin(app, config.routes_enabled, |_| {}, admin_routes);
}

/// The screen.
fn admin_routes(route: &mut Router) {
    route.get("/security_headers", handlers::show);
    route.post("/security_headers", handlers::update);
}
