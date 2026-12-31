//! GP247 front: storefront content, layout blocks, pages and templates.
// @aidlc-unit compat-foundation
// @aidlc-unit frontend-template-dev
// @aidlc-unit front-admin
// @aidlc-unit seo
// @aidlc-story US-CMP-developer-route-override
// @aidlc-story US-admin-shell-server-info-gp247-versions

use gp247_core::admin_shell::admin_slots;
use gp247_core::admin_shell::domain::server_info::Gp247Package;
use gp247_core::compat_foundation::infrastructure::routes::{mount_public, mount_web};
use laravel::config::{Config, Env, Section};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::routing::Router;

pub mod api;
pub mod front_admin;
pub mod frontend_template_dev;
pub mod install;
pub mod install_sample;
pub mod seo;
pub mod storefront;

/// Release number this crate was built at (`CARGO_PKG_VERSION`), as declared to the admin registry.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-server-info-gp247-versions
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

laravel::db::migrations!(fn migrations = "database/migrations");

/// Configuration of `gp247-front`, read from the application environment.
///
/// AI-DLC: unit compat-foundation · story US-CMP-developer-route-override
#[derive(Debug, Clone, Section)]
pub struct FrontConfig {
    /// URL prefix of this crate's routes (`""` = site root).
    #[env("GP247_FRONT_PREFIX", default = "")]
    pub route_prefix: String,
    /// Whether this crate registers its routes at all; when off, the theme asset route goes too, so an application
    /// that turns them off mounts [`routes`] (or its own asset route) itself.
    #[env("GP247_FRONT_ROUTES", default = true)]
    pub routes_enabled: bool,
    /// Directory of installed template packages; relative paths start at the application base path.
    #[env("GP247_THEME_STORAGE", default = "storage/extensions/templates")]
    pub theme_storage: String,
    /// Template used when a store's template is empty or not installed.
    #[env("GP247_THEME_DEFAULT", default = "GP247Front")]
    pub theme_default: String,
    /// Instructions one theme render may run before it stops (about 20 times the heaviest base screen; at most
    /// 1 000 000).
    #[env("GP247_THEME_FUEL", default = 50000)]
    pub theme_fuel: u64,
    /// Longest a theme render may take, in milliseconds.
    #[env("GP247_THEME_TIMEOUT_MS", default = 2000)]
    pub theme_timeout_ms: u64,
    /// Largest page a theme render may produce, in bytes.
    #[env("GP247_THEME_MAX_OUTPUT", default = 5242880)]
    pub theme_max_output: u64,
    /// Threads theme renders run on (`0` = one per CPU).
    #[env("GP247_THEME_WORKERS", default = 0)]
    pub theme_workers: usize,
    /// Longest an extension may take to build the data of its hook partial, in milliseconds; a slower one loses its
    /// partial, the page still renders (ADR-plugin-manager-bundled-plugin-ui-surfaces).
    #[env("GP247_THEME_HOOK_DATA_MS", default = 500)]
    pub theme_hook_data_ms: u64,
}

/// Pages of the storefront, mounted under `GP247_FRONT_PREFIX`.
pub fn routes(route: &mut Router) {
    storefront::infrastructure::routes::web(route);
}

/// Entry point that wires `gp247-front` into an application.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-framework-adapter-layer
pub struct FrontServiceProvider;

impl ServiceProvider for FrontServiceProvider {
    /// Registers the configuration sections declared in this crate and declares its version to the admin registry
    /// (Server info, `gp247:info`, `gp247:doctor`).
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
        admin_slots(config).package(Gp247Package::new(env!("CARGO_PKG_NAME"), VERSION));
        frontend_template_dev::infrastructure::provider::configure(config);
        front_admin::infrastructure::provider::config(config);
        storefront::infrastructure::provider::config(config);
        seo::infrastructure::provider::config(config);
        install::declare(config);
    }

    /// Registers services, migrations and routes of this crate.
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.discover(env!("CARGO_CRATE_NAME"));
        frontend_template_dev::infrastructure::provider::register(app);
        let config = app.config().section::<FrontConfig>().clone();
        mount_web(app, &config.route_prefix, config.routes_enabled, routes);
        mount_public(
            app,
            &config.route_prefix,
            config.routes_enabled,
            frontend_template_dev::infrastructure::provider::routes,
        );
        if config.routes_enabled {
            api::register(app);
        }
        front_admin::infrastructure::provider::register(app);
        storefront::infrastructure::provider::register(app);
        seo::infrastructure::provider::register(app);
    }

    /// Refuses to start when a crate registered invalid theme blocks, hooks or routes.
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        frontend_template_dev::infrastructure::provider::boot(app).await?;
        front_admin::infrastructure::provider::boot(app).await?;
        storefront::infrastructure::provider::boot(app).await?;
        seo::infrastructure::provider::boot(app).await
    }
}
