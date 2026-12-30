//! Wiring of `frontend-template-dev` into the front provider: the storefront's own theme routes, the lock of
//! the extension registries at start, the theme engine singleton, the base assets and the package asset route.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-template-vendor-resident
// @aidlc-story US-TPL-plugin-layout-block-views
// @aidlc-adr ADR-frontend-template-dev-named-blocks-and-hooks
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::path::PathBuf;
use std::time::Duration;

use gp247_core::compat_foundation::infrastructure::routes::normalize_prefix;
use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::plugin_manager::application::active::ActiveExtensions;
use gp247_core::plugin_manager::application::sandbox::pool::SandboxPool;
use gp247_core::plugin_manager::application::sandbox::{SandboxConfig, declare_sandbox_tasks};
use gp247_core::plugin_manager::domain::sandbox::{MAX_MEMORY_MB, MIN_MEMORY_MB};
use laravel::config::Config;
use laravel::container::{Container, Registrar};
use laravel::routing::Router;

use super::{assets, extension_kind};
use crate::FrontConfig;
use crate::frontend_template_dev::application::bundled_template::declared_templates;
use crate::frontend_template_dev::application::extensions::{lock_extensions, theme_extensions};
use crate::frontend_template_dev::application::render::{ThemeEngine, ThemeSettings, base_public};
use crate::frontend_template_dev::application::sandbox_tasks::sandbox_tasks;
use crate::frontend_template_dev::application::theme_engine::EngineLimits;

/// Owner name of the storefront's own theme routes.
const OWNER: &str = "gp247-front";
/// Block view of the store's main banners.
pub const BANNER_BLOCK: &str = "banner_image";
/// Block view of the store's welcome text.
pub const WELCOME_BLOCK: &str = "welcome";
/// Path of the package asset route, under the storefront prefix.
pub const ASSET_ROUTE: &str = "/theme-assets/{key}/{version}/{*path}";
/// Path of the route for the files of declarative plugins, under the storefront prefix.
pub const PLUGIN_ASSET_ROUTE: &str = "/plugin-assets/{key}/{version}/{*path}";

/// Why the application refused to start: a theme limit is out of range, or a crate registered invalid theme blocks,
/// hooks or routes.
#[derive(Debug, thiserror::Error)]
#[error("theme settings or extensions are invalid: {0}")]
pub struct InvalidThemeExtensions(String);

/// Outcome of locking the theme registries, checked in `boot` (registration cannot fail).
struct ThemeLockOutcome(Option<String>);

/// Declares the storefront's own theme routes; runs in the front provider's `config` hook, next to the hooks
/// of every crate that adds blocks, hooks or routes.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn configure(config: &mut Config) {
    let front = config.section::<FrontConfig>().clone();
    let home = match normalize_prefix(&front.route_prefix) {
        prefix if prefix.is_empty() => "/".to_string(),
        prefix => prefix,
    };
    theme_extensions(config)
        .route("front.home", OWNER, move |_| Ok(laravel::url::to(&home)))
        .block(
            BANNER_BLOCK,
            OWNER,
            include_str!("../../../resources/theme/base/blocks/banner_image.html"),
        )
        .block(
            WELCOME_BLOCK,
            OWNER,
            include_str!("../../../resources/theme/base/blocks/welcome.html"),
        );
    gp247_core::system_cli::application::health_checks::health_checks(config)
        .add(std::sync::Arc::new(super::checks::ShippedTemplatesCheck));
    declare_sandbox_tasks(config, sandbox_tasks());
    // WHY skipped on bad settings: `register` reports them and stops the application at boot.
    if let Ok(settings) = settings(config) {
        extension_kind::declare(config, settings.storage, settings.default_key);
    }
}

/// Locks the theme registries, registers the theme engine and serves the base screens' assets.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub fn register(app: &mut Registrar) {
    app.routing().assets("front", base_public());
    let checked = settings(app.config())
        .map_err(|problem| vec![problem])
        .and_then(|settings| lock_extensions(app.config()).map(|extensions| (settings, extensions)));
    match checked {
        Ok((settings, extensions)) => {
            let shipped = declared_templates(app.config());
            app.singleton(move |app: Container| {
                let (settings, extensions, shipped) = (settings.clone(), extensions.clone(), shipped.clone());
                async move {
                    // WHY: without the core's translation store `t()` prints keys; rendering still works.
                    let translations = app.resolve::<CoreTranslations>().await.ok();
                    let engine = ThemeEngine::new(settings, extensions, translations).with_bundled_templates(shipped);
                    // WHY optional: without the processes only what ships with the product is shown.
                    let engine = match app.resolve::<SandboxPool>().await {
                        Ok(sandbox) => engine.with_sandbox(sandbox),
                        Err(_) => engine,
                    };
                    // WHY optional: an application without the plugin manager serves the highest version on disk.
                    Ok(match app.resolve::<ActiveExtensions>().await {
                        Ok(active) => engine.with_active_extensions(active),
                        Err(_) => engine,
                    })
                }
            });
            app.instance(ThemeLockOutcome(None));
        }
        Err(errors) => {
            let message = errors.join("; ");
            tracing::error!(%message, "theme settings or extensions are invalid; the application will not start");
            app.instance(ThemeLockOutcome(Some(message)));
        }
    }
}

/// Files of themes and plugins, mounted under `GP247_FRONT_PREFIX` without a session: the answers may be kept by any cache, so
/// they must not carry the cookie of whoever asked.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn routes(route: &mut Router) {
    route.get(ASSET_ROUTE, assets::show);
    route.get(PLUGIN_ASSET_ROUTE, assets::show_plugin);
}

/// Stops the application when a theme limit is out of range or the theme registries could not be locked, so a
/// broken plugin or setting never renders a half-built storefront.
///
/// # Errors
///
/// [`InvalidThemeExtensions`] listing every problem found.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub async fn boot(app: &Container) -> laravel::Result<()> {
    let outcome = app.resolve::<ThemeLockOutcome>().await?;
    if let Some(message) = &outcome.0 {
        return Err(InvalidThemeExtensions(message.clone()).into());
    }
    // WHY not here: every command starts the application, often as another user than the server (installer); the
    // shipped templates are prepared on first use and reported by `gp247:doctor` (`shipped_templates`).
    Ok(())
}

/// Shortest time an extension gets to build the data of its hook partial, in milliseconds.
pub const MIN_HOOK_DATA_MS: u64 = 50;

/// Largest `GP247_THEME_FUEL`: deep values built within it still fit the render threads' stack.
pub const MAX_FUEL: u64 = 1_000_000;

/// Engine settings from the front configuration; a relative storage path is resolved against the base path.
///
/// # Errors
///
/// A message naming the setting when a limit is zero, the fuel passes [`MAX_FUEL`] or the memory of a sandbox process
/// is out of range.
fn settings(config: &Config) -> Result<ThemeSettings, String> {
    let front = config.section::<FrontConfig>();
    if !(1..=MAX_FUEL).contains(&front.theme_fuel) {
        return Err(format!("GP247_THEME_FUEL must be between 1 and {MAX_FUEL}"));
    }
    if front.theme_timeout_ms == 0 || front.theme_max_output == 0 {
        return Err("GP247_THEME_TIMEOUT_MS and GP247_THEME_MAX_OUTPUT must be above zero".to_string());
    }
    let memory = config.section::<SandboxConfig>().memory_mb;
    if !(MIN_MEMORY_MB..=MAX_MEMORY_MB).contains(&memory) {
        return Err(format!(
            "GP247_THEME_MEMORY_MB must be between {MIN_MEMORY_MB} and {MAX_MEMORY_MB}"
        ));
    }
    let storage = PathBuf::from(&front.theme_storage);
    let storage = if storage.is_absolute() {
        storage
    } else {
        config.app.base_path.join(storage)
    };
    Ok(ThemeSettings {
        storage,
        default_key: front.theme_default.clone(),
        limits: EngineLimits {
            fuel: front.theme_fuel,
            max_output_bytes: usize::try_from(front.theme_max_output).unwrap_or(usize::MAX),
            timeout: Duration::from_millis(front.theme_timeout_ms),
            ..EngineLimits::default()
        },
        asset_prefix: normalize_prefix(&front.route_prefix),
        debug: config.app.debug,
        workers: front.theme_workers,
        // WHY a floor: a zero timeout would silently remove every plugin's part of the pages.
        hook_data_timeout: Duration::from_millis(front.theme_hook_data_ms.max(MIN_HOOK_DATA_MS)),
    })
}
