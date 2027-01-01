//! Wiring of the MCP server into the application.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-package-install

use std::sync::Arc;

use gp247_core::CoreConfig;
use gp247_core::admin_shell::domain::registry::MenuItem;
use gp247_core::admin_shell::domain::route_rule::RouteRule;
use gp247_core::admin_shell::{admin_slots, mount_admin};
use gp247_core::compat_foundation::application::api::config::ApiConfig;
use gp247_core::installer_deploy::install_steps;
use laravel::config::Config;
use laravel::container::Registrar;
use laravel::routing::Router;

use super::endpoint::{self, McpRequests};
use super::install::McpDefaults;
use super::screens;
use crate::McpConfig;
use crate::plugin_mcp_server::application::caller::USE_SCREEN;

/// Admin path of the settings, below the admin prefix.
pub const SETTINGS_PATH: &str = "mcp/settings";

/// Whether this server has MCP at all.
fn is_part(config: &Config) -> bool {
    config.section::<McpConfig>().routes_enabled && config.section::<CoreConfig>().routes_enabled
}

/// Declares the screens and what an installation adds; runs in the crate's `config` hook.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-package-install
pub fn configure(config: &mut Config) {
    install_steps(config).add(Arc::new(McpDefaults));
    if !is_part(config) {
        return;
    }
    admin_slots(config)
        .route(RouteRule::new(USE_SCREEN))
        .route(RouteRule::new(format!("{USE_SCREEN}/*")))
        .route(RouteRule::new(SETTINGS_PATH))
        .menu(
            MenuItem::link("system.mcp", "admin.menu_titles.mcp", USE_SCREEN)
                .parent("system")
                .icon("server")
                .order(61),
        );
}

/// Mounts the address of the agents and the screens.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-endpoint
pub fn register(app: &mut Registrar) {
    app.instance(McpRequests::default());
    if !is_part(app.config()) {
        return;
    }
    mount_admin(app, true, |_| {}, admin_routes);
    if app.config().section::<ApiConfig>().mode {
        app.routing().api(endpoint::routes);
    }
}

/// The two screens.
fn admin_routes(route: &mut Router) {
    route.get("/mcp/tokens", screens::tokens);
    route.post("/mcp/tokens", screens::create);
    route.post("/mcp/tokens/{id}/revoke", screens::revoke);
    route.get("/mcp/settings", screens::settings);
    route.post("/mcp/settings", screens::save_settings);
}
