//! GP247 MCP: Model Context Protocol server for GP247 sites.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-package-install
// @aidlc-story US-admin-shell-server-info-gp247-versions

pub mod plugin_mcp_server;

use gp247_core::admin_shell::admin_slots;
use gp247_core::admin_shell::domain::server_info::Gp247Package;
use laravel::config::{Config, Env, Section};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use plugin_mcp_server::infrastructure::provider;

/// Release number this crate was built at (`CARGO_PKG_VERSION`), as declared to the admin registry.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-server-info-gp247-versions
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Configuration of `gp247-mcp`, read from the application environment.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-package-install
#[derive(Debug, Clone, Section)]
pub struct McpConfig {
    /// Whether this server has MCP at all; `false` registers neither its address nor its screens.
    #[env("GP247_MCP_ROUTES", default = true)]
    pub routes_enabled: bool,
}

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
        provider::configure(config);
    }

    /// Registers services and routes of this crate.
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        provider::register(app);
    }
}
