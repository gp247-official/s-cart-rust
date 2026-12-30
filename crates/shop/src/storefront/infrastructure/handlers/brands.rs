//! `GET /brand` (S10, every brand) and `GET /brand/{alias}` (S01 with the brand chosen in the filter).
// @aidlc-unit storefront
// @aidlc-story US-LW-005
// @aidlc-story US-LW-store-single-owner-read
// @aidlc-adr ADR-storefront-catalog-read-model

use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::json;

use crate::storefront::application::catalog_read::CatalogUrls;
use crate::storefront::application::listing::ListingFilter;
use crate::storefront::infrastructure::item_list::{Item, item_list};
use crate::storefront::infrastructure::respond::{ListingQuery, ListingSpec, listing, listing_seo, prepare};
use crate::storefront::infrastructure::routes::{RouteUrls, brand_index_route_url, brand_route_url};
use gp247_front::storefront::infrastructure::handlers::not_found::not_found;

/// Lists the store's brands.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub async fn index(session: Session) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::ItemList, &session).await?;
    let title = shop.t("front.brands").await;
    let items = shop
        .taxonomy
        .brands
        .iter()
        .map(|b| Item {
            name: b.name.clone(),
            url: RouteUrls.brand(&b.alias),
            image_url: b.image.clone(),
        })
        .collect();
    item_list(shop, title, items, ("brand.all", brand_index_route_url())).await
}

/// Lists the products of a brand; an unknown brand is a 404 page.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-005
pub async fn show(
    Params(alias): Params<String>,
    session: Session,
    Query(mut query): Query<ListingQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::ProductList, &session).await?;
    let Some(brand) = shop.taxonomy.brand(&alias).cloned() else {
        return not_found(&session).await;
    };
    // WHY: the brand page pre-selects its brand in the shopper's filter (ADR PHP livewire-page-context-props).
    if query.brand.as_deref().is_none_or(|value| value.trim().is_empty()) {
        query.brand = Some(brand.alias.clone());
    }
    let subject = json!({
        "id": brand.id,
        "name": brand.name,
        "url": RouteUrls.brand(&brand.alias),
        "image_url": brand.image,
    });
    let spec = ListingSpec {
        screen: ScreenId::ProductList,
        title: brand.name.clone(),
        keyword: String::new(),
        description: String::new(),
        trail: vec![(brand.name.clone(), String::new())],
        pinned: ListingFilter::default(),
        subject: Some(("brand", subject)),
        seo: listing_seo(
            "brand.detail",
            brand_route_url(&brand.alias),
            true,
            Some(("brand", &brand.id)),
        ),
    };
    listing(shop, &request, query, spec).await
}
