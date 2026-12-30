//! `GET /tag/{alias}`: products carrying a tag (S01); closed when product tags are off.
// @aidlc-unit storefront
// @aidlc-story US-LW-product-tag-filter
// @aidlc-adr ADR-storefront-catalog-read-model

use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::json;

use crate::storefront::application::listing::ListingFilter;
use crate::storefront::infrastructure::respond::{ListingQuery, ListingSpec, listing, listing_seo, prepare};
use crate::storefront::infrastructure::routes::tag_route_url;
use gp247_front::storefront::infrastructure::handlers::not_found::not_found;

/// Lists the products of a tag; an unknown or inactive tag, or tags switched off, is a 404 page.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-product-tag-filter
pub async fn show(
    Params(alias): Params<String>,
    session: Session,
    Query(query): Query<ListingQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::ProductList, &session).await?;
    let Some(tag) = shop.taxonomy.tag(&alias).filter(|_| shop.settings.tags).cloned() else {
        return not_found(&session).await;
    };
    let spec = ListingSpec {
        screen: ScreenId::ProductList,
        title: tag.name.clone(),
        keyword: String::new(),
        description: String::new(),
        trail: vec![(tag.name.clone(), String::new())],
        pinned: ListingFilter {
            tag: Some(tag.id),
            ..ListingFilter::default()
        },
        subject: Some(("tag", json!({ "name": tag.name, "alias": tag.alias }))),
        seo: listing_seo("shop.tag", tag_route_url(&tag.alias), true, None),
    };
    listing(shop, &request, query, spec).await
}
