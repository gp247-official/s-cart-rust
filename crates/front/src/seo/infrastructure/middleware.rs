//! Global storefront middleware (runs before routing, after the core binds the store): removes the language segment
//! and the content suffix from the path so one route table serves every public URL, and keeps the request facts the
//! page head needs (ADR-seo-url-scheme). Files the owner put at the root of `public/`, redirects and the 404 log hook in
//! here too (ADR-seo-redirect-and-not-found).
// @aidlc-unit seo
// @aidlc-story US-SEO-002
// @aidlc-story US-SEO-003
// @aidlc-story US-SEO-006
// @aidlc-story US-SEO-not-found-log
// @aidlc-story US-seo-public-root-files
// @aidlc-adr ADR-seo-url-scheme
// @aidlc-adr ADR-seo-redirect-and-not-found

use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::kernel::StoreId;
use laravel::http::{File, IntoResponse, Method, Next, Redirect, Request, Response, StatusCode, middleware};

use crate::seo::application::not_found_log;
use crate::seo::application::redirects::{RedirectDirectory, RedirectTarget};
use crate::seo::domain::not_found_filter::should_record;
use crate::seo::domain::public_file::public_file_name;

use crate::seo::application::config::scheme;
use crate::seo::application::head::{REQUEST_CONTEXT_KEY, SeoRequest};
use crate::seo::domain::url_scheme::{is_storefront_path, parse_query, strip};
use crate::storefront::application::cms;

/// Rewrites public storefront paths to route paths and records the request facts for the page head.
///
/// AI-DLC: unit seo · story US-SEO-002
#[middleware]
pub async fn storefront_url(request: Request, next: Next) -> laravel::Result<Response> {
    let admin_prefix = laravel::config().section::<CoreConfig>().admin_prefix.clone();
    let path = request.uri().path().to_string();
    if !is_storefront_path(&path, &admin_prefix) {
        return Ok(next.run(request).await);
    }
    let method = request.method().clone();
    let readable = method == Method::GET || method == Method::HEAD;
    // WHY here: the router would give the address to `/{alias}`, and below the name loses its `.html`.
    if readable && let Some(file) = public_file(&path).await {
        return Ok(file.into_response());
    }
    let store = current_store().unwrap_or_else(StoreId::root);
    if readable && let Some(target) = redirect_for(&store, &path).await {
        let status = if target.code == 302 { 302 } else { 301 };
        return Ok(Redirect::to(&target.to).status(status).into_response());
    }
    let referer = request.header("referer").map(str::to_string);
    let scheme = scheme();
    let languages: Vec<String> = if scheme.lang_in_url {
        cms::languages()
            .await
            .map(|languages| languages.into_iter().map(|language| language.code).collect())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let stripped = strip(&path, scheme.lang_in_url, &languages, &scheme.suffix);
    let query = request.uri().query().map(str::to_string);
    laravel::context::add_hidden(
        REQUEST_CONTEXT_KEY,
        SeoRequest {
            path: path.clone(),
            query: query.as_deref().map(parse_query).unwrap_or_default(),
            url_locale: stripped.lang.clone(),
        },
    );
    // WHY: `/gp247_admin.html` or `/vi/api/...` must not become an alias of the admin area, the API or the health
    // route — rules a proxy keys on those prefixes would be bypassed. Such a path is left as it came (not found).
    let request = if stripped.path == path || !is_storefront_path(&stripped.path, &admin_prefix) {
        request
    } else {
        rewrite(request, &stripped.path, query.as_deref())?
    };
    let response = next.run(request).await;
    if response.status() == StatusCode::NOT_FOUND && should_record(method.as_str(), &path, &admin_prefix) {
        log_not_found(&store, &path, referer.as_deref()).await;
    }
    Ok(response)
}

/// The file at the root of `public/` that `path` names, when there is one.
async fn public_file(path: &str) -> Option<File> {
    let name = public_file_name(path)?;
    let on_disk = laravel::config().app.public_path(name);
    let is_file = tokio::fs::metadata(&on_disk)
        .await
        .is_ok_and(|metadata| metadata.is_file());
    // WHY relative: `File` resolves it against the base path of the application, as `public_path` does.
    is_file.then(|| File::new(format!("public/{name}")))
}

/// The active redirect of `path` in `store`; a failure is reported and the request goes on.
async fn redirect_for(store: &StoreId, path: &str) -> Option<RedirectTarget> {
    let directory = laravel::resolve::<RedirectDirectory>().await.ok()?;
    match directory.find(store, path).await {
        Ok(found) => found,
        Err(error) => {
            tracing::warn!(%error, "redirect lookup failed; the request continues");
            None
        }
    }
}

/// Counts a 404 answer when the store logs them; a failure is reported and the answer stays as it is.
async fn log_not_found(store: &StoreId, path: &str, referer: Option<&str>) {
    if !not_found_log::enabled(store).await {
        return;
    }
    if let Err(error) = not_found_log::record(store, path, referer).await {
        laravel::report(error);
    }
}

/// `request` with its path replaced by `path` (query kept).
fn rewrite(request: Request, path: &str, query: Option<&str>) -> laravel::Result<Request> {
    let mut inner = request.into_http();
    let mut target = String::with_capacity(path.len() + query.map_or(0, str::len) + 1);
    target.push_str(path);
    if let Some(query) = query {
        target.push('?');
        target.push_str(query);
    }
    let mut parts = inner.uri().clone().into_parts();
    parts.path_and_query = Some(
        target
            .parse()
            .map_err(|error| laravel::Error::msg(format!("invalid storefront path after rewrite: {error}")))?,
    );
    *inner.uri_mut() = parts
        .try_into()
        .map_err(|error| laravel::Error::msg(format!("invalid storefront URI after rewrite: {error}")))?;
    Ok(Request::from_http(inner))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stripped_address_of_the_admin_area_or_the_api_is_not_a_storefront_path() {
        let languages = vec!["en".to_string(), "vi".to_string()];
        for path in [
            "/gp247_admin.html",
            "/up.html",
            "/vi/gp247_admin/page",
            "/en/api/orders",
        ] {
            let stripped = strip(path, true, &languages, ".html");
            assert!(!is_storefront_path(&stripped.path, "gp247_admin"), "{path}");
        }
    }

    #[test]
    fn admin_api_and_assets_are_not_storefront_paths() {
        assert!(is_storefront_path("/product/a.html", "gp247_admin"));
        assert!(is_storefront_path("/", "gp247_admin"));
        assert!(!is_storefront_path("/gp247_admin/product", "gp247_admin"));
        assert!(!is_storefront_path("/GP247_ADMIN", "gp247_admin"));
        assert!(!is_storefront_path("/api/x", "gp247_admin"));
        assert!(!is_storefront_path("/vendor/core/a.css", "gp247_admin"));
        assert!(!is_storefront_path("/theme-assets/x/y.css", "gp247_admin"));
        assert!(!is_storefront_path("/plugin-assets/x/y.css", "gp247_admin"));
    }
}
