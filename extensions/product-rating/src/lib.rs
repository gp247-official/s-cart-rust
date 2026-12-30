//! Product ratings and reviews for S-Cart (bundled plugin `ProductRating`): signed-in customers rate what they bought
//! (one review per order, or one per product when the store does not require a purchase), the shop approves,
//! rejects with a listed reason or answers in public, and the stars reach the product page and search engines.
//!
//! It is the reference for a bundled plugin with a user interface on both sides (ADR-plugin-manager-bundled-plugin-ui-surfaces):
//! - storefront: a partial on the hook `shop_product_detail_bottom`, owned by the extension (shown only where it
//!   runs) and fed by its own [`application::hook_data::ReviewBox`]; form routes behind `extension_enabled`;
//! - admin: React pages under `resources/js/pages` (`product-rating::Reviews`) and a settings form, behind the admin
//!   fence and `extension_enabled`;
//! - data: migrations of its own tables under `database/migrations`, run with `migrate` whether it is on or off.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-storefront-hook
// @aidlc-story US-product-rating-submit-review
// @aidlc-adr ADR-plugin-manager-bundled-product-rating
// @aidlc-adr ADR-plugin-manager-bundled-plugin-ui-surfaces

pub mod application;
pub mod domain;
pub mod infrastructure;
pub mod install;

use std::sync::Arc;

use gp247_core::compat_foundation::infrastructure::routes::mount_web;
use gp247_core::plugin_manager::application::bundled::{BundledPlugin, declare_bundled};
use gp247_front::frontend_template_dev::domain::blocks::PartialExtension;
use gp247_front::frontend_template_dev::theme_extensions;
use gp247_front::seo::application::registry::seo_extensions;
use gp247_shop::ShopConfig;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use application::hook_data::ReviewBox;
use application::seo_rating::SeoRating;

/// Extension key (`configKey` of the manifest).
pub const CONFIG_KEY: &str = "ProductRating";

/// Release number of this plugin.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The manifest of the plugin (`gp247.json`), compiled in.
pub const MANIFEST: &str = include_str!("../gp247.json");

/// Hook the review box attaches to.
pub const HOOK: &str = "shop_product_detail_bottom";

laravel::db::migrations!(fn migrations = "database/migrations");

/// Entry point that wires the plugin into an application.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
pub struct ProductRatingServiceProvider;

impl ServiceProvider for ProductRatingServiceProvider {
    /// Declares the plugin (off until an administrator turns it on), its admin screens, its review box and the
    /// rating of its products for search engines.
    fn config(&self, config: &mut Config, _env: &Env) {
        let mut plugin = BundledPlugin::from_manifest(MANIFEST);
        for item in infrastructure::admin::menu_items() {
            plugin = plugin.menu(item);
        }
        declare_bundled(config, plugin);
        infrastructure::admin::declare_admin(config);
        install::declare(config);
        theme_extensions(config).extension_hook(
            HOOK,
            PartialExtension::plugin(CONFIG_KEY),
            include_str!("../resources/views/review_box.html"),
            Some(Arc::new(ReviewBox)),
        );
        seo_extensions(config).rating_resolver(Arc::new(SeoRating));
    }

    /// Registers the migrations, the texts command and the routes.
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.discover(env!("CARGO_CRATE_NAME"));
        infrastructure::admin::mount_admin(app);
        let shop = app.config().section::<ShopConfig>().clone();
        mount_web(
            app,
            &shop.route_prefix,
            shop.routes_enabled,
            infrastructure::storefront::routes,
        );
    }
}
