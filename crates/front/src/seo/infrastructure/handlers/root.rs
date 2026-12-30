//! Special files answered by the root path `/{alias}` before CMS pages: sitemap child files (`sitemap-…xml`) and
//! the IndexNow key file `<key>.txt` (ADR-seo-url-scheme).
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-indexnow
// @aidlc-adr ADR-seo-url-scheme

use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::kernel::StoreId;
use laravel::http::{IntoResponse, Response, StatusCode};

use super::sitemap::serve;
use crate::seo::application::indexnow;
use crate::seo::domain::indexnow::key_of_file;
use crate::seo::domain::sitemap_plan::is_sitemap_child;

/// The response for `alias` when it names a special file; `None` for anything else (a CMS page).
///
/// # Errors
///
/// Database, cache or disk failures of the special file.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn special(alias: &str) -> laravel::Result<Option<Response>> {
    if is_sitemap_child(alias) {
        return serve(alias).await.map(Some);
    }
    if let Some(key) = key_of_file(alias) {
        return Ok(Some(indexnow_key(key).await));
    }
    Ok(None)
}

/// The IndexNow key file: the key as text when the store switched IndexNow on with exactly this key, else 404.
async fn indexnow_key(key: &str) -> Response {
    let store = current_store().unwrap_or_else(StoreId::root);
    if indexnow::enabled(&store).await && same_key(&indexnow::key(&store).await, key) {
        key.to_string()
            .into_response()
            .with_header("content-type", "text/plain; charset=UTF-8")
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

/// Whether the two keys are equal, compared without stopping at the first difference.
fn same_key(stored: &str, asked: &str) -> bool {
    stored.len() == asked.len()
        && stored
            .bytes()
            .zip(asked.bytes())
            .fold(0u8, |difference, (a, b)| difference | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sitemap_child_names_are_special() {
        assert!(is_sitemap_child("sitemap-products-2.xml"));
        assert!(is_sitemap_child("sitemap-pages-pt-BR-1.xml"));
        assert!(!is_sitemap_child("sitemap-.xml"));
        assert!(!is_sitemap_child("sitemap-a_b.xml"));
        assert!(!is_sitemap_child("about"));
    }
}
