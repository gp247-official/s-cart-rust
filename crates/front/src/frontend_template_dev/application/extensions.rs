//! What crates and plugins add to templates — block views, hook partials, published routes — collected in the
//! application's configuration and locked once when the front provider registers.
//!
//! The builder lives in the application's [`Config`], not in a global, so each application (and each test
//! application running in parallel) has its own registries.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-plugin-layout-block-views
// @aidlc-story US-TPL-storefront-plugin-hooks
// @aidlc-adr ADR-frontend-template-dev-named-blocks-and-hooks
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers
// @aidlc-adr ADR-plugin-manager-bundled-plugin-ui-surfaces

use std::collections::BTreeMap;
use std::sync::Arc;

use laravel::config::Config;
use laravel::embed::Embedded;

use super::hook_data::SharedHookData;
use super::routes::{RouteArgs, ThemeRoutes};
use crate::frontend_template_dev::domain::blocks::{BlockRegistry, HookRegistry, PartialExtension, PartialSource};

/// Providers of hook data by `(hook, owner)`.
pub type HookDataProviders = BTreeMap<(String, String), SharedHookData>;

/// Template extensions declared so far; refused registrations are kept as errors until the lock.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-storefront-plugin-hooks
#[derive(Clone, Default)]
pub struct ThemeExtensions {
    blocks: BlockRegistry,
    hooks: HookRegistry,
    routes: ThemeRoutes,
    base_views: Vec<(String, Embedded)>,
    hook_data: HookDataProviders,
    errors: Vec<String>,
}

impl ThemeExtensions {
    /// Registers the view of block `name` (used when the active template has no `blocks/<name>.html`).
    pub fn block(&mut self, name: &str, owner: &str, source: impl Into<PartialSource>) -> &mut Self {
        if let Err(error) = self.blocks.register(name, owner, source.into()) {
            self.errors.push(error.to_string());
        }
        self
    }

    /// Declares a new hook whose partials receive the screen value under `context_key`.
    pub fn declare_hook(&mut self, name: &str, context_key: &str) -> &mut Self {
        if let Err(error) = self.hooks.declare(name, context_key) {
            self.errors.push(error.to_string());
        }
        self
    }

    /// Attaches a partial of `owner` to hook `name`.
    pub fn hook(&mut self, name: &str, owner: &str, source: impl Into<PartialSource>) -> &mut Self {
        if let Err(error) = self.hooks.attach(name, owner, source.into()) {
            self.errors.push(error.to_string());
        }
        self
    }

    /// Attaches a partial of `extension` to hook `name`: it renders only for the stores where the extension runs,
    /// and receives the object `data` builds as `hook_data` (ADR-plugin-manager-bundled-plugin-ui-surfaces).
    ///
    /// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
    pub fn extension_hook(
        &mut self,
        name: &str,
        extension: PartialExtension,
        source: impl Into<PartialSource>,
        data: Option<SharedHookData>,
    ) -> &mut Self {
        let owner = extension.key.clone();
        match self.hooks.attach_extension(name, extension, source.into()) {
            Ok(()) => {
                if let Some(provider) = data {
                    self.hook_data.insert((name.to_string(), owner), provider);
                }
            }
            Err(error) => self.errors.push(error.to_string()),
        }
        self
    }

    /// Publishes route `name` for `route()` in templates.
    pub fn route<F>(&mut self, name: &str, owner: &str, builder: F) -> &mut Self
    where
        F: Fn(&RouteArgs) -> laravel::Result<String> + Send + Sync + 'static,
    {
        if let Err(error) = self.routes.register(name, owner, Arc::new(builder)) {
            self.errors.push(error.to_string());
        }
        self
    }

    /// Adds the base screens of `owner` (a crate's `laravel::embed!("resources/theme/base")`), looked up after the
    /// platform base screens of the front crate, in registration order. Each owner adds one directory; its view names
    /// must not repeat another source's (shop uses `shop_*` names), since the first source that has a view wins.
    ///
    /// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
    // @aidlc-adr ADR-storefront-screen-context-contributors
    pub fn base_views(&mut self, owner: &str, views: Embedded) -> &mut Self {
        if self.base_views.iter().any(|(existing, _)| existing == owner) {
            self.errors
                .push(format!("base views of `{owner}` are already registered"));
        } else {
            self.base_views.push((owner.to_string(), views));
        }
        self
    }

    /// Locks the registries.
    ///
    /// # Errors
    ///
    /// Every refused registration, so a broken plugin stops the application at start.
    pub fn lock(mut self) -> Result<LockedExtensions, Vec<String>> {
        if !self.errors.is_empty() {
            return Err(self.errors);
        }
        self.blocks.lock();
        self.hooks.lock();
        Ok(LockedExtensions {
            blocks: Arc::new(self.blocks),
            hooks: Arc::new(self.hooks),
            routes: Arc::new(self.routes),
            base_views: self.base_views.into_iter().map(|(_, views)| views).collect(),
            hook_data: Arc::new(self.hook_data),
        })
    }
}

/// The locked registries the renderer reads.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
#[derive(Clone)]
pub struct LockedExtensions {
    /// Block views.
    pub blocks: Arc<BlockRegistry>,
    /// Hook partials.
    pub hooks: Arc<HookRegistry>,
    /// Published routes.
    pub routes: Arc<ThemeRoutes>,
    /// Base screens of other crates, after the platform base screens.
    pub base_views: Arc<[Embedded]>,
    /// Providers of the extension hook partials.
    pub hook_data: Arc<HookDataProviders>,
}

impl Default for LockedExtensions {
    fn default() -> Self {
        Self {
            blocks: Arc::default(),
            hooks: Arc::default(),
            routes: Arc::default(),
            base_views: Arc::from(Vec::new()),
            hook_data: Arc::default(),
        }
    }
}

impl std::fmt::Debug for LockedExtensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LockedExtensions")
            .field("blocks", &self.blocks)
            .field("hooks", &self.hooks)
            .field("routes", &self.routes)
            .field("base_views", &self.base_views.len())
            .field("hook_data", &self.hook_data.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Template extensions of the application being configured; call it from a provider's `config` hook.
///
/// ```ignore
/// fn config(&self, config: &mut Config, _env: &Env) {
///     theme_extensions(config)
///         .route("product.detail", "shop", |args| laravel::url::route(product::show, args.get("alias", 0)))
///         .hook("shop_product_detail_bottom", "product-rating", include_str!("../views/rating.html"));
/// }
/// ```
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-storefront-plugin-hooks
pub fn theme_extensions(config: &mut Config) -> &mut ThemeExtensions {
    if config.get::<ThemeExtensions>().is_none() {
        config.set(ThemeExtensions::default());
    }
    config
        .get_mut::<ThemeExtensions>()
        .expect("theme extensions were inserted just above")
}

/// Locks every extension declared in `config`.
///
/// # Errors
///
/// Every refused registration (duplicate names, unknown hooks, malformed names).
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
pub fn lock_extensions(config: &Config) -> Result<LockedExtensions, Vec<String>> {
    config.get::<ThemeExtensions>().cloned().unwrap_or_default().lock()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_every_kind_and_locks() {
        let mut extensions = ThemeExtensions::default();
        extensions
            .block("banner_image", "front", "<img>")
            .declare_hook("front_footer", "store")
            .hook("front_footer", "plugin", "x")
            .route("front.home", "front", |_| Ok("/".into()));
        let locked = extensions.lock().unwrap();
        assert!(locked.blocks.get("banner_image").is_some());
        assert!(locked.routes.contains("front.home"));
        assert!(
            locked
                .hooks
                .hooks()
                .any(|(name, spec)| name == "front_footer" && spec.partials.len() == 1)
        );
    }

    struct Nothing;

    impl super::super::hook_data::HookDataProvider for Nothing {
        fn provide<'a>(
            &'a self,
            _input: &'a super::super::hook_data::HookDataInput,
        ) -> super::super::hook_data::HookDataFuture<'a> {
            Box::pin(async { Ok(serde_json::json!({})) })
        }
    }

    #[test]
    fn an_extension_partial_keeps_its_data_provider_and_refuses_a_second_attachment() {
        let mut extensions = ThemeExtensions::default();
        extensions
            .extension_hook(
                "shop_product_detail_bottom",
                PartialExtension::plugin("ProductRating"),
                "r",
                Some(Arc::new(Nothing)),
            )
            .extension_hook(
                "shop_product_detail_bottom",
                PartialExtension::plugin("Other"),
                "o",
                None,
            );
        let locked = extensions.clone().lock().unwrap();
        assert!(
            locked
                .hook_data
                .contains_key(&("shop_product_detail_bottom".to_string(), "ProductRating".to_string()))
        );
        assert_eq!(locked.hook_data.len(), 1);
        extensions.extension_hook(
            "shop_product_detail_bottom",
            PartialExtension::plugin("ProductRating"),
            "again",
            Some(Arc::new(Nothing)),
        );
        assert_eq!(extensions.lock().unwrap_err().len(), 1);
    }

    #[test]
    fn refused_registrations_stop_the_lock_with_every_error() {
        let mut extensions = ThemeExtensions::default();
        extensions
            .block("banner_image", "front", "a")
            .block("banner_image", "plugin", "b")
            .hook("no_such_hook", "plugin", "c")
            .route("Bad Name", "plugin", |_| Ok(String::new()));
        let errors = extensions.lock().unwrap_err();
        assert_eq!(errors.len(), 3, "{errors:?}");
    }

    #[test]
    fn an_owner_adds_its_base_screens_once() {
        let views = crate::frontend_template_dev::application::render::base_views();
        let mut extensions = ThemeExtensions::default();
        extensions.base_views("shop", views).base_views("cms", views);
        assert_eq!(extensions.clone().lock().unwrap().base_views.len(), 2);
        extensions.base_views("shop", views);
        assert_eq!(extensions.lock().unwrap_err().len(), 1);
    }
}
