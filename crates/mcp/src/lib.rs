//! GP247 MCP: Model Context Protocol server for GP247 sites.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-developer-route-override
// @aidlc-story US-admin-shell-server-info-gp247-versions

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

/// Configuration of `gp247-mcp`, read from the application environment.
///
/// AI-DLC: unit compat-foundation · story US-CMP-developer-route-override
#[derive(Debug, Clone, Section)]
pub struct McpConfig {
    /// URL prefix of this crate's routes (`""` = site root).
    #[env("GP247_MCP_PREFIX", default = "mcp")]
    pub route_prefix: String,
    /// Whether this crate registers its routes at all.
    #[env("GP247_MCP_ROUTES", default = true)]
    pub routes_enabled: bool,
}

/// Routes of this crate (MCP endpoint), mounted under `GP247_MCP_PREFIX`; added by their own bolts.
pub fn routes(_route: &mut Router) {}

/// Entry point that wires `gp247-mcp` into an application.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-framework-adapter-layer
pub struct McpServiceProvider;

impl ServiceProvider for McpServiceProvider {
    /// Registers the configuration sections declared in this crate and declares its version to the admin registry
    /// (Server info, `gp247:info`, `gp247:doctor`).
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
        admin_slots(config).package(Gp247Package::new(env!("CARGO_PKG_NAME"), VERSION));
    }

    /// Registers services, migrations and routes of this crate.
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        let config = app.config().section::<McpConfig>().clone();
        mount_web(app, &config.route_prefix, config.routes_enabled, routes);
    }
}
