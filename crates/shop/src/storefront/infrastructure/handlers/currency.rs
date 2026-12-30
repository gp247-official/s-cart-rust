//! `GET /currency/{code}`: keeps an active currency as the display currency and goes back to the page on this site
//! the shopper came from.
// @aidlc-unit storefront
// @aidlc-story US-storefront-currency-display-precision
// @aidlc-adr ADR-storefront-interaction-endpoints

use gp247_front::storefront::domain::safe_redirect::back_path;
use laravel::prelude::*;

use crate::storefront::application::display_currency::{CURRENCY_SESSION_KEY, active_currencies};

/// Switches the display currency when `code` is active; an inactive code changes nothing.
///
/// # Errors
///
/// Database failures reading the currencies.
///
/// AI-DLC: unit storefront · story US-storefront-currency-display-precision
pub async fn switch(Params(code): Params<String>, session: Session, request: Request) -> laravel::Result<Redirect> {
    let code = code.to_ascii_uppercase();
    if active_currencies()
        .await?
        .iter()
        .any(|currency| currency.code.as_str() == code)
    {
        session.put(CURRENCY_SESSION_KEY, code);
    }
    let target = back_path(None, request.header("referer"), &request.origin(), "/");
    Ok(Redirect::to(&target).status(303))
}
