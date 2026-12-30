//! A store its owner closed for maintenance (ADR-storefront-maintenance-mode): customers get one page with `503` on
//! every storefront route, signed-in administrators keep browsing the store and see a reminder on top of every page.
//! The check sits in the layer every storefront route runs through, the sitemap included, so the admin area, the API,
//! webhooks, payment links, static files and robots.txt never meet it.
// @aidlc-unit storefront
// @aidlc-story US-DEP-005
// @aidlc-story US-SEO-maintenance-status
// @aidlc-adr ADR-storefront-maintenance-mode

use gp247_core::admin_shell::AdminUser;
use gp247_core::compat_foundation::application::store_state::StoreStates;
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::kernel::{Locale, StoreId};
use laravel::axum::body::to_bytes;
use laravel::http::{IntoResponse, Json, Request, Response, StatusCode};
use laravel::prelude::{data, view};
use serde_json::json;

use super::cms::{self, MaintenanceTexts};
use super::context::{page_locale, translate};
use crate::frontend_template_dev::domain::escape::escape_html;
use crate::storefront::domain::maintenance::insert_after_body_tag;

/// Seconds after which a browser or a crawler may ask again.
const RETRY_AFTER: &str = "3600";
/// Code of the answer scripts get.
const CLOSED_CODE: &str = "store_maintenance";
/// Look of the reminder; inline, because it must show on any template.
const NOTE_STYLE: &str =
    "margin:0;padding:8px 16px;background:#fef3c7;color:#78350f;text-align:center;font:600 14px/1.5 sans-serif";

/// What happens to a storefront request.
///
/// AI-DLC: unit storefront · story US-DEP-005
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// The store is open: nothing to do.
    Open,
    /// The store is closed and an administrator is looking at it.
    Administrator,
    /// The store is closed to this visitor.
    Closed,
}

/// Store of the request.
fn store() -> StoreId {
    current_store().unwrap_or_else(StoreId::root)
}

/// Whether `request` may go on. While the store is open this costs one look in the memory of the process.
///
/// # Errors
///
/// A missing service (a wiring error).
///
/// AI-DLC: unit storefront · story US-DEP-005
pub async fn gate(request: &Request) -> laravel::Result<Gate> {
    let states = laravel::resolve::<StoreStates>().await?;
    if !states.in_maintenance(&store()).await {
        return Ok(Gate::Open);
    }
    // WHY before customers are recognized: the session user of the application is the administrator only until the
    // customers' guard is loaded.
    let administrator = match request.user::<AdminUser>().await {
        Ok(user) => user.is_some_and(|user| user.is_active()),
        Err(error) => {
            tracing::warn!(%error, "cannot tell whether an administrator asks; showing the maintenance page");
            false
        }
    };
    Ok(if administrator {
        Gate::Administrator
    } else {
        Gate::Closed
    })
}

/// The answer customers get while the store is closed: `503`, so search engines keep what they indexed.
///
/// # Errors
///
/// Database or view failures.
///
/// AI-DLC: unit storefront · story US-DEP-005
pub async fn closed_response(request: &Request) -> laravel::Result<Response> {
    let locale = page_locale(request.session()?).await?;
    let text = label(
        &locale,
        "store.maintenance.text",
        "We are updating our store. Please come back soon.",
    )
    .await;
    let response = if request.expects_json() {
        Json(json!({ "ok": false, "code": CLOSED_CODE, "message": text })).into_response()
    } else {
        closed_page(&locale, &text).await?
    };
    Ok(response
        .with_status(StatusCode::SERVICE_UNAVAILABLE)
        .with_header("retry-after", RETRY_AFTER)
        .with_header("cache-control", "no-store"))
}

/// The maintenance page in `locale`.
async fn closed_page(locale: &Locale, text: &str) -> laravel::Result<Response> {
    let store = store();
    let profile = cms::store_content(&store, locale).await?.profile;
    let MaintenanceTexts { content, .. } = cms::maintenance_texts(&store, locale).await?;
    let is_rtl = cms::languages()
        .await?
        .iter()
        .any(|language| language.code == locale.as_str() && language.rtl);
    let title = label(locale, "store.maintenance.title", "We will be back soon").await;
    let stylesheet = laravel::url::vendor_asset("front", "theme/gp247-components.css");
    let locale = locale.as_str();
    Ok(view(
        "front::maintenance",
        data! { locale, is_rtl, title, text, stylesheet, content, store => profile },
    )
    .into_response())
}

/// `response` as an administrator sees it while the store is closed: the reminder on top of an HTML page, and never
/// kept by a cache that could show it to somebody else.
///
/// # Errors
///
/// Database failures; a page that cannot be read.
///
/// AI-DLC: unit storefront · story US-DEP-005
pub async fn with_reminder(response: Response, locale: &Locale) -> laravel::Result<Response> {
    let response = response.with_header("cache-control", "no-store, private");
    let is_html = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.starts_with("text/html"));
    if !is_html {
        return Ok(response);
    }
    let note = cms::maintenance_texts(&store(), locale).await?.note;
    let note = if note.trim().is_empty() {
        label(locale, "store.maintenance.note", "Maintenance mode").await
    } else {
        note
    };
    let strip = format!(
        r#"<p role="status" style="{NOTE_STYLE}" data-testid="storefront-maintenance-note">{}</p>"#,
        escape_html(&note)
    );
    let (mut parts, body) = response.into_http().into_parts();
    let bytes = to_bytes(body, usize::MAX)
        .await
        .map_err(|error| laravel::Error::msg(format!("the page could not be read: {error}")))?;
    let page = insert_after_body_tag(&String::from_utf8_lossy(&bytes), &strip);
    parts.headers.remove("content-length");
    parts.headers.remove("etag");
    Ok(Response::from_http(laravel::axum::http::Response::from_parts(
        parts,
        page.into(),
    )))
}

/// `key` in `locale`, or `english` when no translation is loaded.
async fn label(locale: &Locale, key: &str, english: &str) -> String {
    let text = translate(locale, key).await;
    if text == key { english.to_owned() } else { text }
}
