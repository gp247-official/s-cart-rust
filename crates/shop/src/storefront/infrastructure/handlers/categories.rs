//! `GET /category` (S10, every category) and `GET /category/{alias}` (S01 of the category and its sub-categories).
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
use crate::storefront::infrastructure::routes::{RouteUrls, category_index_route_url, category_route_url};
use gp247_front::storefront::infrastructure::handlers::not_found::not_found;

/// Lists the store's categories.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub async fn index(session: Session) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::ItemList, &session).await?;
    let title = shop.t("front.categories").await;
    let items = shop
        .taxonomy
        .categories
        .iter()
        .map(|c| Item {
            name: c.name.clone(),
            url: RouteUrls.category(&c.alias),
            image_url: c.image.clone(),
        })
        .collect();
    item_list(shop, title, items, ("category.all", category_index_route_url())).await
}

/// Lists the products of a category and its sub-categories; an unknown category is a 404 page.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-005
pub async fn show(
    Params(alias): Params<String>,
    session: Session,
    Query(query): Query<ListingQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::ProductList, &session).await?;
    let Some(category) = shop.taxonomy.category(&alias).cloned() else {
        return not_found(&session).await;
    };
    let subject = json!({
        "id": category.id,
        "name": category.name,
        "url": RouteUrls.category(&category.alias),
        "image_url": category.image,
    });
    let spec = ListingSpec {
        screen: ScreenId::ProductList,
        title: category.name.clone(),
        keyword: category.keyword.clone(),
        description: category.description.clone(),
        trail: vec![(category.name.clone(), String::new())],
        pinned: ListingFilter {
            categories: Some(shop.taxonomy.with_subcategories(&category.id)),
            ..ListingFilter::default()
        },
        subject: Some(("category", subject)),
        seo: listing_seo(
            "category.detail",
            category_route_url(&category.alias),
            true,
            Some(("category", &category.id)),
        ),
    };
    listing(shop, &request, query, spec).await
}
