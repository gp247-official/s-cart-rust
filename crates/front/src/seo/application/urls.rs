//! Storefront URLs as the public sees them (language segment, `.html` suffix) — the one place links, canonical URLs,
//! hreflang alternates, the sitemap, automatic redirects and IndexNow get them from — and the base URL of a store
//! for work done outside a request (sitemap job, IndexNow).
// @aidlc-unit seo
// @aidlc-story US-SEO-002
// @aidlc-story US-SEO-003
// @aidlc-adr ADR-seo-url-scheme

use std::time::Duration;

use gp247_core::compat_foundation::application::content_cache;
use gp247_core::compat_foundation::application::store_directory::STORES_GROUP;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::kernel::StoreId;
use laravel::db;

use super::config::{FrontSeoConfig, scheme};
use crate::seo::domain::url_scheme::{decorate, split_origin};

/// How long a store's base URL is kept when no store write moved the version.
const BASE_TTL: Duration = Duration::from_secs(600);

/// `url` (a route URL) as published in the language of the page: with `/{lang}` when the language is in the URL,
/// and the suffix when `suffixed`.
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn storefront_url(url: &str, suffixed: bool) -> String {
    let locale = current_locale();
    localized_url(url, Some(locale.as_str()), suffixed)
}

/// `url` in language `lang` (ignored when the language is not part of URLs); the home page never carries it.
///
/// AI-DLC: unit seo · story US-SEO-003
pub fn localized_url(url: &str, lang: Option<&str>, suffixed: bool) -> String {
    localized_url_with(&scheme(), url, lang, suffixed)
}

/// [`localized_url`] under an explicit URL scheme.
///
/// AI-DLC: unit seo · story US-SEO-003
pub fn localized_url_with(scheme: &FrontSeoConfig, url: &str, lang: Option<&str>, suffixed: bool) -> String {
    let (_, path) = split_origin(url);
    let is_home = path.is_empty() || path == "/" || path.starts_with(['?', '#']);
    let lang = lang.filter(|_| scheme.lang_in_url && !is_home);
    decorate(url, lang, &scheme.suffix, suffixed)
}

/// `url` moved onto `base` (`https://shop.example`), keeping path and query.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn rebase(url: &str, base: &str) -> String {
    let (_, rest) = split_origin(url);
    let rest = if rest.is_empty() { "/" } else { rest };
    format!("{}{rest}", base.trim_end_matches('/'))
}

/// Scheme and host of a store for work outside a request: the scheme of `APP_URL` with the store's domain, or the
/// origin of `APP_URL` when the store has no domain (never `APP_URL`'s path — PHP doubled it).
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub async fn store_base_url(store: &StoreId) -> laravel::Result<String> {
    let app_url = laravel::config().app.url.clone();
    let key = format!("gp247:seo:store_domain:{}", store.as_str());
    let id = store.as_str().to_string();
    let domain: String = content_cache::remember(&[STORES_GROUP], &key, BASE_TTL, async move || {
        let rows = db::table("gp247_admin_store")
            .filter(db::col("id").eq(id.as_str()))
            .pluck::<Option<String>>("domain")
            .await?;
        Ok(rows.into_iter().next().flatten().unwrap_or_default())
    })
    .await?;
    Ok(base_url(&app_url, &domain))
}

/// Base URL from `APP_URL` and a store domain.
pub fn base_url(app_url: &str, domain: &str) -> String {
    let (origin, _) = split_origin(app_url.trim());
    let scheme = origin.split_once("://").map_or("https", |(scheme, _)| scheme);
    let host = domain
        .trim()
        .trim_end_matches('/')
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or_default();
    if host.is_empty() {
        origin.to_string()
    } else {
        format!("{scheme}://{host}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_bases_take_the_app_scheme_and_the_store_domain() {
        assert_eq!(base_url("https://app.test/shop", ""), "https://app.test");
        assert_eq!(base_url("https://app.test", "shop2.test/"), "https://shop2.test");
        assert_eq!(base_url("http://app.test", "https://shop2.test/x"), "http://shop2.test");
    }

    #[test]
    fn urls_move_to_another_base() {
        assert_eq!(
            rebase("http://localhost/product/a.html?x=1", "https://s.test/"),
            "https://s.test/product/a.html?x=1"
        );
        assert_eq!(rebase("http://localhost", "https://s.test"), "https://s.test/");
    }

    #[test]
    fn outside_an_application_the_php_defaults_apply() {
        assert_eq!(
            localized_url("https://s.test/product/a", Some("vi"), true),
            "https://s.test/product/a.html"
        );
        assert_eq!(localized_url("https://s.test/", Some("vi"), true), "https://s.test/");
    }
}
