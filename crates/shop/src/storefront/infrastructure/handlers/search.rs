//! `GET /search?keyword=…`: product search (S03), never indexed by search engines.
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-story US-LW-005
// @aidlc-adr ADR-storefront-product-search-index

use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use laravel::http::Response;
use laravel::prelude::*;

use crate::storefront::application::listing::ListingFilter;
use crate::storefront::domain::search::tokenizer::keyword;
use crate::storefront::infrastructure::respond::{ListingQuery, ListingSpec, listing, listing_seo, prepare};
use crate::storefront::infrastructure::routes::search_route_url;

/// Searches the store's products.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub async fn show(session: Session, Query(query): Query<ListingQuery>, request: Request) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::ShopSearch, &session).await?;
    let searched = keyword(query.keyword.as_deref().unwrap_or_default());
    let label = shop.t("front.search").await;
    let title = if searched.is_empty() {
        label.clone()
    } else {
        format!("{label}: {searched}")
    };
    let spec = ListingSpec {
        screen: ScreenId::ShopSearch,
        title,
        keyword: String::new(),
        description: String::new(),
        trail: vec![(label, String::new())],
        pinned: ListingFilter::default(),
        subject: None,
        seo: listing_seo("front.search", search_route_url(), true, None),
    };
    listing(shop, &request, query, spec).await
}
