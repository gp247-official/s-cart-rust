//! Storefront routes of the front crate (home page, language switch, CMS pages, sitemap and robots files, the
//! not-found fallback) and their names for `route()` in templates.
// @aidlc-unit storefront
// @aidlc-unit seo
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-SEO-002
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers
// @aidlc-adr ADR-seo-url-scheme

use laravel::config::Config;
use laravel::routing::Router;

use super::handlers::{home, locale, not_found, page};
use crate::frontend_template_dev::application::extensions::theme_extensions;
use crate::seo::application::urls::storefront_url;
use crate::seo::infrastructure::handlers::sitemap;
use crate::storefront::application::visitor::recognize_visitor;

/// Owner of the routes published here.
const OWNER: &str = "gp247-front";
/// Path of the language switch, under the storefront prefix.
pub const LOCALE_PATH: &str = "/locale/{code}";

/// Mounts the storefront routes of the front crate.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn web(route: &mut Router) {
    route.middleware(recognize_visitor).group(|route| {
        route.get("/", home::show);
        route.get(LOCALE_PATH, locale::switch);
        // WHY here: the sitemap closes with the pages it lists while the store is in maintenance.
        route.get("/sitemap.xml", sitemap::root);
        route.get("/sitemap.css", sitemap::stylesheet);
    });
    // WHY outside: search engines read an error on robots.txt as "the whole site is off limits"
    // (ADR-storefront-maintenance-mode).
    route.get("/robots.txt", sitemap::robots);
    // WHY: one root parameter route — CMS pages, sitemap child files and the IndexNow key file share it, since the
    // router cannot match `{alias}.html` nor two differently named parameters at the root (ADR-seo-url-scheme).
    route.middleware(recognize_visitor).group(|route| {
        route.get("/{alias}", page::show);
        route.fallback(not_found::fallback);
    });
}

/// Publishes `front.locale` for templates (`front.home` is published by the template engine).
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn declare(config: &mut Config) {
    theme_extensions(config)
        .route("front.locale", OWNER, |args| {
            let code = args.get("code", 0).unwrap_or_default();
            laravel::url::route(locale::switch, code)
        })
        .route("front.page.detail", OWNER, |args| {
            let alias = args.get("alias", 0).unwrap_or_default();
            laravel::url::route(page::show, alias).map(|url| storefront_url(&url, true))
        });
}

/// Route URL of the CMS page `alias` (no language, no suffix); `None` when the route is not mounted.
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn page_url(alias: &str) -> Option<String> {
    laravel::url::route(page::show, alias.to_string()).ok()
}

/// URL that switches the storefront to `code` (`#` when the route is not mounted, as in a bare test application).
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub fn locale_url(code: &str) -> String {
    laravel::url::route(locale::switch, code).unwrap_or_else(|_| "#".to_string())
}
