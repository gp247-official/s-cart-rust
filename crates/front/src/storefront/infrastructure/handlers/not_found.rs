//! The one "not found" answer of the storefront: the template's `screen/notfound` inside the full layout with HTTP
//! 404, for unknown URLs (the fallback) and for every handler that finds nothing (ADR-seo-redirect-and-not-found).
// @aidlc-unit seo
// @aidlc-story US-SEO-006
// @aidlc-story US-admin-shell-inertia-react-shell
// @aidlc-adr ADR-seo-redirect-and-not-found

use gp247_core::admin_shell::is_admin_path;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::compat_foundation::infrastructure::routes::normalize_prefix;
use laravel::http::{Request, Response, StatusCode};
use laravel::prelude::Session;
use serde::Serialize;

use crate::frontend_template_dev::application::render::render_screen;
use crate::frontend_template_dev::domain::common_context::CommonContext;
use crate::frontend_template_dev::domain::screen::ScreenId;
use crate::seo::application::head::{SeoHead, SeoPage, current_request, head};
use crate::storefront::application::context::{prepare_page, translate};

/// Context of the not-found screen (data map F04).
///
/// AI-DLC: unit seo · story US-SEO-006
#[derive(Debug, Serialize)]
pub struct NotFoundContext {
    /// Common variables.
    #[serde(flatten)]
    pub common: CommonContext,
    /// Page title.
    pub title: String,
    /// Specific message.
    pub msg: Option<String>,
    /// Head of the page.
    pub seo: SeoHead,
}

/// The not-found page of the current store, HTTP 404.
///
/// # Errors
///
/// Database failures of the store's content.
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn not_found(session: &Session) -> laravel::Result<Response> {
    let page = prepare_page(ScreenId::NotFound, session).await?;
    let title = translate(&page.locale, "front.page_not_found_title").await;
    let home = laravel::url::to("/");
    // WHY: the page stands for the missing address, not for the home page — a canonical to the home would tell
    // search engines to merge the two.
    let here = laravel::url::to(&format!("/{}", current_request().path.trim_start_matches('/')));
    let seo = head(
        &page,
        SeoPage {
            localized: false,
            canonical: Some(here),
            ..SeoPage::new("front.notfound", home, title.clone())
        },
    )
    .await;
    let context = NotFoundContext {
        common: page.common,
        title,
        msg: None,
        seo,
    };
    let mut response = render_screen(ScreenId::NotFound, context, page.render).await?;
    if response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::NOT_FOUND;
    }
    Ok(response)
}

/// Fallback of the site (`GET` / `HEAD` matching no route). A wrong address of the admin area answers with the error page
/// of the admin area, never with a page of the shop.
///
/// # Errors
///
/// `404` for an address of the admin area; database failures of the store's content.
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn fallback(request: Request) -> laravel::Result<Response> {
    let config = laravel::config();
    let core = config.section::<CoreConfig>();
    let prefix = normalize_prefix(&core.admin_prefix);
    // WHY the two conditions: without core routes there is no admin area, and an empty prefix would match every address.
    if core.routes_enabled && !prefix.is_empty() && is_admin_path(&prefix, request.path()) {
        return Err(laravel::abort(404));
    }
    not_found(request.session()?).await
}
