//! Public SEO files: `/sitemap.xml`, its child files, `/sitemap.css` and `/robots.txt` of the store of the domain.
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-store-single-owner-sitemap
// @aidlc-adr ADR-seo-sitemap-build

use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::kernel::StoreId;
use laravel::http::{File, IntoResponse, Response, StatusCode};

use crate::seo::application::config::{keys, settings};
use crate::seo::application::sitemap::{self, ROOT_FILE};
use crate::seo::domain::robots_txt::served;

/// The human-readable stylesheet the sitemaps point at.
const STYLESHEET: &str = include_str!("../../../../resources/seo/sitemap.css");

/// Store of the request (the root store outside a store context).
fn store() -> StoreId {
    current_store().unwrap_or_else(StoreId::root)
}

/// `GET /sitemap.xml`.
///
/// # Errors
///
/// Database, cache or disk failures.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn root() -> laravel::Result<Response> {
    serve(ROOT_FILE).await
}

/// A sitemap file of the current store, or 404.
///
/// # Errors
///
/// Database, cache or disk failures.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn serve(name: &str) -> laravel::Result<Response> {
    match sitemap::file(&store(), name).await? {
        Some(path) => Ok(File::new(path)
            .content_type("application/xml; charset=UTF-8")
            .into_response()),
        None => Ok(StatusCode::NOT_FOUND.into_response()),
    }
}

/// `GET /sitemap.css`.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn stylesheet() -> Response {
    STYLESHEET
        .into_response()
        .with_header("content-type", "text/css; charset=UTF-8")
        .with_header("cache-control", "public, max-age=86400")
}

/// `GET /robots.txt`: the store's text (default when blank), always naming the sitemap.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn robots() -> Response {
    let store = store();
    let custom = settings(&store).await.get(keys::ROBOTS_TXT).map(str::to_string);
    let admin_prefix = laravel::config().section::<CoreConfig>().admin_prefix.clone();
    let sitemap_url = laravel::url::to("/sitemap.xml");
    served(custom.as_deref(), &admin_prefix, &sitemap_url)
        .into_response()
        .with_header("content-type", "text/plain; charset=UTF-8")
}
