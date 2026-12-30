//! What the shop declares to the front's SEO (ADR-seo-extension-registries): products, categories and brands as
//! content types with SEO of their own, cart / checkout / account routes and listing filters as noindex, and the
//! catalog sitemap sources.
// @aidlc-unit seo
// @aidlc-story US-SEO-content-type-registry
// @aidlc-story US-SEO-robots-meta
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-seo-extension-registries

use std::sync::Arc;

use gp247_front::seo::application::registry::{ContentSource, ContentType, seo_extensions};
use laravel::config::Config;

use super::sitemap_sources::CatalogSitemap;
use crate::ShopConfig;
use crate::storefront::infrastructure::routes::{brand_route_url, category_route_url, product_route_url};

/// Routes of private or transactional pages kept out of search results.
const NOINDEX_ROUTES: [&str; 6] = [
    "cart",
    "cart.*",
    "checkout*",
    "order.*",
    "customer.*",
    "payment_request.*",
];
/// Query parameters that make a listing a filtered page.
const FILTER_PARAMS: [&str; 4] = ["filter_sort", "price", "brand", "keyword"];

/// Addresses of the shop that are not content pages (a tag has no SEO of its own).
const RESERVED_PATHS: [&str; 15] = [
    "cart",
    "checkout",
    "checkout-confirm",
    "checkout-prepare",
    "checkout-process",
    "currency",
    "customer",
    "order-add",
    "order-pay",
    "order-success",
    "pay",
    "search",
    "tag",
    "wishlist",
    "compare",
];

/// Declares the shop's SEO extensions; runs in the shop provider's `config` hook.
///
/// AI-DLC: unit seo · story US-SEO-content-type-registry
pub fn declare(config: &mut Config) {
    let shop = config.section::<ShopConfig>();
    let (prefix, webhooks) = (shop.route_prefix.clone(), shop.shipping_webhook_prefix.clone());
    let seo = seo_extensions(config);
    for path in RESERVED_PATHS {
        seo.reserved_path(&format!("{prefix}/{path}"));
    }
    seo.reserved_path(&webhooks);
    seo.content_type(ContentType {
        key: "product".to_string(),
        label: "admin.seo.type_product".to_string(),
        route: Some("product.detail"),
        url: Some(Arc::new(|alias: &str| Some(product_route_url(alias)))),
        source: Some(ContentSource {
            table: "gp247_shop_product",
            description_table: Some("gp247_shop_product_description"),
            foreign_key: "product_id",
            name_column: "name",
            description_column: Some("description"),
            edit_path: Some("product/edit/{id}"),
        }),
    })
    .content_type(ContentType {
        key: "category".to_string(),
        label: "admin.seo.type_category".to_string(),
        route: Some("category.detail"),
        url: Some(Arc::new(|alias: &str| Some(category_route_url(alias)))),
        source: Some(ContentSource {
            table: "gp247_shop_category",
            description_table: Some("gp247_shop_category_description"),
            foreign_key: "category_id",
            name_column: "name",
            description_column: Some("description"),
            edit_path: Some("category?edit={id}"),
        }),
    })
    .content_type(ContentType {
        key: "brand".to_string(),
        label: "admin.seo.type_brand".to_string(),
        route: Some("brand.detail"),
        url: Some(Arc::new(|alias: &str| Some(brand_route_url(alias)))),
        source: Some(ContentSource {
            table: "gp247_shop_brand",
            description_table: None,
            foreign_key: "id",
            name_column: "name",
            description_column: None,
            edit_path: Some("brand?edit={id}"),
        }),
    });
    for route in NOINDEX_ROUTES {
        seo.noindex_route(route);
    }
    for param in FILTER_PARAMS {
        seo.noindex_param(param);
    }
    seo.sitemap_source(
        "products",
        "admin.seo.sitemap_include_products",
        "seo.sitemap_include_products",
        Arc::new(CatalogSitemap::Products),
    )
    .sitemap_source(
        "categories",
        "admin.seo.sitemap_include_categories",
        "seo.sitemap_include_categories",
        Arc::new(CatalogSitemap::Categories),
    )
    .sitemap_source(
        "brands",
        "admin.seo.sitemap_include_brands",
        "seo.sitemap_include_brands",
        Arc::new(CatalogSitemap::Brands),
    );
}
