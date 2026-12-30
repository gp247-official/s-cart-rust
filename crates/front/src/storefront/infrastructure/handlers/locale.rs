//! `GET /locale/{code}`: keeps an active language as the storefront language and goes back to the page on this
//! site the visitor came from (never another host — Logical Design §11 #8).
// @aidlc-unit storefront
// @aidlc-story US-LW-store-single-owner-read
// @aidlc-story US-SEO-003
// @aidlc-adr ADR-storefront-interaction-endpoints

use laravel::prelude::*;

use crate::seo::application::config::scheme;
use crate::seo::domain::url_scheme::switch_language;
use crate::storefront::application::cms;
use crate::storefront::application::context::LOCALE_SESSION_KEY;
use crate::storefront::domain::safe_redirect::back_path;

/// Switches the language when `code` is active; an inactive code changes nothing.
///
/// # Errors
///
/// Database failures reading the active languages.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub async fn switch(Params(code): Params<String>, session: Session, request: Request) -> laravel::Result<Redirect> {
    let languages: Vec<String> = cms::languages()
        .await?
        .into_iter()
        .map(|language| language.code)
        .collect();
    let active = languages.contains(&code);
    if active {
        session.put(LOCALE_SESSION_KEY, code.clone());
    }
    let mut target = back_path(None, request.header("referer"), &request.origin(), "/");
    // WHY (US-SEO-003): with the language in the URL, going back to the same path would show the old language again;
    // the visitor lands on the same page in the new one.
    if active && scheme().lang_in_url {
        target = switch_language(&target, &languages, &code);
    }
    Ok(Redirect::to(&target).status(303))
}
