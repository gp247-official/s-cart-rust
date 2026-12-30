//! `GET /product` (S01, every product) and `GET /product/{alias}` (S02, the product page).
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-storefront-catalog-listing-scales
// @aidlc-story US-LW-commerce-tracking-events
// @aidlc-adr ADR-storefront-catalog-read-model
// @aidlc-adr ADR-storefront-interaction-endpoints

use gp247_front::frontend_template_dev::application::render::render_screen;
use gp247_front::frontend_template_dev::domain::common_context::CommonContext;
use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use laravel::http::Response;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Map, Value, json};

use gp247_front::seo::application::head::{SeoPage, absolute};

use crate::seo::jsonld::product_facts;
use crate::storefront::application::catalog_read::ProductCard;
use crate::storefront::application::listing::ListingFilter;
use crate::storefront::application::product_detail::{ProductDetail, count_view, find, related};
use crate::storefront::infrastructure::respond::{ListingQuery, ListingSpec, listing, listing_seo, prepare, seo_head};
use crate::storefront::infrastructure::routes::{cart_add_url, product_index_route_url, product_route_url};
use gp247_front::storefront::infrastructure::handlers::not_found::not_found;

/// Lists every product of the store.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-catalog-listing-scales
pub async fn index(session: Session, Query(query): Query<ListingQuery>, request: Request) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::ProductList, &session).await?;
    let title = shop.t("front.all_product").await;
    let spec = ListingSpec {
        screen: ScreenId::ProductList,
        keyword: String::new(),
        description: String::new(),
        trail: vec![(title.clone(), String::new())],
        title,
        pinned: ListingFilter::default(),
        subject: None,
        seo: listing_seo("product.all", product_index_route_url(), false, None),
    };
    listing(shop, &request, query, spec).await
}

/// Context of the product page (data map S02).
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Debug, Serialize)]
pub struct ProductContext {
    /// Common variables.
    #[serde(flatten)]
    pub common: CommonContext,
    /// Page title.
    pub title: String,
    /// Meta description.
    pub description: String,
    /// Meta keywords.
    pub keyword: String,
    /// Product id.
    #[serde(rename = "productId")]
    pub product_id: String,
    /// The product.
    pub product: ProductDetail,
    /// Related products.
    #[serde(rename = "productRelation")]
    pub product_relation: Vec<ProductCard>,
    /// Image for social previews.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub og_image: Option<String>,
    /// Layout page.
    pub layout_page: &'static str,
    /// Breadcrumbs.
    pub breadcrumbs: Vec<Value>,
    /// Form action adding to the cart.
    pub cart_add_url: String,
    /// Storefront script of the base screens.
    pub shop_script_url: String,
    /// Data of the blocks on the page.
    pub block_data: Map<String, Value>,
    /// Head of the page.
    pub seo: Value,
}

/// Shows the product page; an unknown product, or one of another store, is a 404 page.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn show(Params(alias): Params<String>, session: Session, request: Request) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::ProductDetail, &session).await?;
    let Some(product) = find(&shop.cards(), &alias).await? else {
        return not_found(&session).await;
    };
    count_view(&product.card.id).await;
    let relation = related(&shop.cards(), &product, shop.settings.related_products).await?;
    let mut trail: Vec<(String, String)> = product
        .categories
        .first()
        .map(|category| vec![(category.name.clone(), category.url.clone())])
        .unwrap_or_default();
    trail.push((product.card.name.clone(), String::new()));
    let trail_refs: Vec<(&str, &str)> = trail.iter().map(|(t, u)| (t.as_str(), u.as_str())).collect();
    let breadcrumbs = shop.breadcrumbs(&trail_refs).await;
    let event = json!({
        "event": "view_item",
        "currency": shop.currency.code.as_str(),
        "value": product.card.price_final,
        "items": [{
            "id": product.card.id,
            "sku": product.card.sku,
            "name": product.card.name,
            "price": product.card.price_final,
            "qty": 1,
        }],
    });
    let facts = product_facts(&product.card, &product.images, shop.currency.code.as_str()).await?;
    let seo_page = SeoPage {
        suffixed: true,
        description: Some(product.card.description.clone()),
        keyword: Some(product.keyword.clone()),
        image: product.images.first().and_then(|image| absolute(image)),
        subject: Some(("product".to_string(), product.card.id.clone())),
        product: Some((product.card.id.clone(), facts)),
        ..SeoPage::new(
            "product.detail",
            product_route_url(&product.card.alias),
            product.card.name.clone(),
        )
    };
    let seo = seo_head(&shop, seo_page, &breadcrumbs).await;
    let mut shop = shop;
    shop.page.common.commerce_events.push(event);
    let context = ProductContext {
        title: seo.title.clone(),
        description: seo.description.clone().unwrap_or_default(),
        keyword: seo.keywords.clone().unwrap_or_default(),
        seo: serde_json::to_value(&seo)?,
        product_id: product.card.id.clone(),
        og_image: product.images.first().cloned(),
        product_relation: relation,
        layout_page: ScreenId::ProductDetail.layout_page().unwrap_or("shop_product_detail"),
        breadcrumbs,
        cart_add_url: cart_add_url(),
        shop_script_url: crate::storefront::infrastructure::routes::script_url(),
        block_data: shop.page.block_data,
        common: shop.page.common,
        product,
    };
    // WHY: extension partials on this page page through their own lists (`review_page`).
    let query = gp247_front::seo::domain::url_scheme::parse_query(request.uri().query().unwrap_or_default());
    render_screen(ScreenId::ProductDetail, context, shop.page.render.with_query(query)).await
}
