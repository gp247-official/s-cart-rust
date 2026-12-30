//! What a rendering template asks the application for — labels, storefront URLs, asset URLs and the platform's own
//! views. The server answers from its services; a template that renders in a sandbox process gets the same answers
//! through [`super::sandbox_host::SandboxHost`], so both places run the same engine.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers

use std::sync::Arc;

use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::kernel::Locale;
use laravel::embed::Embedded;

use super::render::base_views;
use super::routes::{RouteArgs, ThemeRoutes};

/// What URL helpers print during a validation dry run.
pub const DRY_RUN_URL: &str = "#";

/// The application as templates see it. Errors are messages for the template author; they never hold the arguments
/// outside debug, since those may be customer data and errors are logged.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
pub trait ThemeHost: Send + Sync {
    /// Whether errors carry the template source and referenced values (`APP_DEBUG`).
    fn debug(&self) -> bool;

    /// The text of `key` in `locale` with `params` filled in; the key itself without a translation.
    fn translate(&self, locale: &Locale, key: &str, params: &[(&str, &str)]) -> String;

    /// The URL of published route `name`; a dry run only checks that the route exists.
    ///
    /// # Errors
    ///
    /// An unknown route, or one that cannot be built from `args`.
    fn route(&self, name: &str, args: &RouteArgs, dry_run: bool) -> Result<String, String>;

    /// The URL of file `path` in `public/` of version `version` of package `key`.
    ///
    /// # Errors
    ///
    /// Outside an application context.
    fn package_asset(&self, key: &str, version: &str, path: &str) -> Result<String, String>;

    /// The URL of file `path` in `public/` of version `version` of declarative plugin `key`.
    ///
    /// # Errors
    ///
    /// Outside an application context.
    fn plugin_asset(&self, key: &str, version: &str, path: &str) -> Result<String, String>;

    /// The URL of asset `path` of the platform's base screens, empty when there is none.
    ///
    /// # Errors
    ///
    /// Outside an application context (a dry run needs none).
    fn base_asset(&self, path: &str, dry_run: bool) -> Result<String, String>;

    /// Source of the base view `name`, `None` when no base source has it.
    ///
    /// # Errors
    ///
    /// The view exists but cannot be read.
    fn base_view(&self, name: &str) -> Result<Option<String>, String>;
}

/// Shared services the allowlisted functions use inside the server.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Clone)]
pub struct EngineServices {
    /// Translations for `t()`; without them `t()` prints the key.
    pub translations: Option<Arc<CoreTranslations>>,
    /// Published routes for `route()`.
    pub routes: Arc<ThemeRoutes>,
    /// Path prefix of the storefront (`""` or `/shop`), for package asset URLs.
    pub asset_prefix: String,
    /// Assets of the base screens (`theme/<path>` under the `front` vendor namespace).
    pub base_public: Option<Embedded>,
    /// Base screens other crates registered (`ThemeExtensions::base_views`), looked up after the platform's.
    pub extra_base: Arc<[Embedded]>,
    /// Whether errors carry the template source and referenced values (`APP_DEBUG`); never in production,
    /// where values may hold customer data.
    pub debug: bool,
}

impl Default for EngineServices {
    fn default() -> Self {
        Self {
            translations: None,
            routes: Arc::default(),
            asset_prefix: String::new(),
            base_public: None,
            extra_base: Arc::from(Vec::new()),
            debug: false,
        }
    }
}

impl ThemeHost for EngineServices {
    fn debug(&self) -> bool {
        self.debug
    }

    fn translate(&self, locale: &Locale, key: &str, params: &[(&str, &str)]) -> String {
        match &self.translations {
            Some(store) => store.snapshot().translate(locale, key, None, params),
            None => key.to_string(),
        }
    }

    fn route(&self, name: &str, args: &RouteArgs, dry_run: bool) -> Result<String, String> {
        if dry_run {
            return if self.routes.contains(name) {
                Ok(DRY_RUN_URL.to_string())
            } else {
                Err(format!("route `{name}` is not registered"))
            };
        }
        require_application(&format!("route(\"{name}\")"))?;
        self.routes.url(name, args).map_err(|error| {
            if self.debug {
                error.to_string()
            } else {
                format!("route `{name}` could not be built")
            }
        })
    }

    fn package_asset(&self, key: &str, version: &str, path: &str) -> Result<String, String> {
        require_application("asset()")?;
        Ok(laravel::url::to(&format!(
            "{}/theme-assets/{key}/{version}/{path}",
            self.asset_prefix
        )))
    }

    fn plugin_asset(&self, key: &str, version: &str, path: &str) -> Result<String, String> {
        require_application("asset()")?;
        Ok(laravel::url::to(&format!(
            "{}/plugin-assets/{key}/{version}/{path}",
            self.asset_prefix
        )))
    }

    fn base_asset(&self, path: &str, dry_run: bool) -> Result<String, String> {
        let file = format!("theme/{path}");
        if !self.base_public.is_some_and(|public| public.get(&file).is_some()) {
            tracing::debug!(path, "theme asset not found");
            return Ok(String::new());
        }
        if dry_run {
            return Ok(DRY_RUN_URL.to_string());
        }
        require_application("asset()")?;
        Ok(laravel::url::vendor_asset("front", &file))
    }

    /// The platform's base screens first, then those other crates registered.
    fn base_view(&self, name: &str) -> Result<Option<String>, String> {
        std::iter::once(&base_views())
            .chain(self.extra_base.iter())
            .find_map(|views| views.get(name).map(|bytes| bytes.to_vec()))
            .map(|bytes| String::from_utf8(bytes).map_err(|_| format!("base view `{name}` is not UTF-8")))
            .transpose()
    }
}

/// Fails unless the caller runs inside an application context (URL helpers need it).
fn require_application(function: &str) -> Result<(), String> {
    if laravel::context::Context::current().is_some() {
        Ok(())
    } else {
        Err(format!("{function} needs the application context"))
    }
}
