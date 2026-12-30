//! Wiring of the shop storefront: route names, layout page types, the context contributor and the base screens of
//! the shop, declared in the shop provider's `config` hook (before front locks its registries).
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-adr ADR-storefront-screen-context-contributors

use std::sync::Arc;

use gp247_core::system_cli::application::health_checks::health_checks;
use gp247_front::frontend_template_dev::application::extensions::theme_extensions;
use gp247_front::storefront::application::contributors::context_contributors;
use gp247_front::storefront::application::visitor::register_visitor_layer;
use laravel::config::Config;

use super::checks::{CaptchaNotRunningCheck, CheckoutWithoutPaymentCheck, VerifyWithoutMailCheck};
use super::contributor::{HOME_PRODUCTS_BLOCK, ShopContributor};
use super::middleware::ShopVisitorLayer;
use super::routes::{self, OWNER};
use super::search_check::ProductSearchCheck;

/// Base screens of the shop (`screen/shop_*`, `components/shop_*`, `blocks/shop_*`).
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn base_views() -> laravel::embed::Embedded {
    laravel::embed!("resources/theme/base")
}

/// Declares everything the shop adds to the storefront.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn config(config: &mut Config) {
    routes::declare(config);
    theme_extensions(config).base_views(OWNER, base_views()).block(
        HOME_PRODUCTS_BLOCK,
        OWNER,
        include_str!("../../../resources/theme/base/blocks/shop_product_home.html"),
    );
    context_contributors(config).add(OWNER, Arc::new(ShopContributor));
    register_visitor_layer(config, Arc::new(ShopVisitorLayer));
    health_checks(config).add(Arc::new(VerifyWithoutMailCheck));
    health_checks(config).add(Arc::new(CheckoutWithoutPaymentCheck));
    health_checks(config).add(Arc::new(CaptchaNotRunningCheck));
    health_checks(config).add(Arc::new(ProductSearchCheck));
}
