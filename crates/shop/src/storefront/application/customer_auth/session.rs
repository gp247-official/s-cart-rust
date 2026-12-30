//! The customer's part of the browser session. Administrators and customers share one session, so signing a customer in
//! or out touches only the customer's own keys. The entry carries a fingerprint of the password hash: a new password,
//! from whichever screen, ends every other session at its next request, and a locked account ends them all
//! (ADR-storefront-customer-session-guard decisions 2, 3 and 7).
// @aidlc-unit storefront
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-story US-LW-password-change-revokes-api-sessions
// @aidlc-adr ADR-storefront-customer-session-guard

use gp247_core::compat_foundation::application::keyed_mac::{keyed_mac, keyed_mac_matches};
use gp247_core::compat_foundation::infrastructure::session_store::keep_session;
use laravel::prelude::Session;
use serde::{Deserialize, Serialize};

use super::account::{CustomerAccount, find_account};
use crate::storefront::application::cart::CART_SESSION_KEY;
use crate::storefront::domain::product_list::ListKind;

/// Session key of the signed-in customer (a sibling of the administrators' `_auth.web`).
pub const CUSTOMER_SESSION_KEY: &str = "_auth.customer";
/// Session key of the page to open after signing in; apart from the administrators' `url.intended`.
pub const INTENDED_SESSION_KEY: &str = "gp247_customer_intended";
/// Session key of the checkout drafts.
pub const CHECKOUT_SESSION_KEY: &str = "gp247_checkout";
/// Session key of the orders just placed.
pub const RECENT_ORDERS_SESSION_KEY: &str = "gp247_recent_orders";
/// Purpose of the fingerprint.
const FINGERPRINT: &str = "customer-session";

/// The signed-in customer as the session keeps them.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SignedIn {
    id: String,
    fingerprint: String,
}

/// Parts the fingerprint of `account` covers.
fn parts(account: &CustomerAccount) -> [&str; 2] {
    [
        account.id.as_str(),
        account.password.as_ref().map_or("", |hash| hash.as_str()),
    ]
}

/// Fingerprint of the credentials of `account` as they are now.
///
/// # Errors
///
/// The application has no valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub fn fingerprint(account: &CustomerAccount) -> laravel::Result<String> {
    keyed_mac(FINGERPRINT, &parts(account))
}

/// Whether `code` was made from the credentials `account` has now.
///
/// # Errors
///
/// The application has no valid `APP_KEY`.
pub fn fingerprint_matches(account: &CustomerAccount, code: &str) -> laravel::Result<bool> {
    keyed_mac_matches(FINGERPRINT, &parts(account), code)
}

/// Puts `account` in the session under a new session id, so an id known before signing in is worth nothing. The rest
/// of the session (the cart, the language) stays.
///
/// # Errors
///
/// Session failures; no valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub fn open(session: &Session, account: &CustomerAccount) -> laravel::Result<()> {
    session.regenerate()?;
    keep_session();
    session.put(
        CUSTOMER_SESSION_KEY,
        SignedIn {
            id: account.id.clone(),
            fingerprint: fingerprint(account)?,
        },
    );
    Ok(())
}

/// Removes everything that belongs to the customer from the session — the sign-in, the cart and the wish and comparison
/// lists (a signed-in customer's stay in the database), the checkout and the orders just placed — so the next person at
/// this browser sees none of it. An administrator signed in on the same browser stays signed in.
///
/// # Errors
///
/// Session failures.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub fn close(session: &Session) -> laravel::Result<()> {
    for key in [
        CUSTOMER_SESSION_KEY,
        INTENDED_SESSION_KEY,
        CART_SESSION_KEY,
        CHECKOUT_SESSION_KEY,
        RECENT_ORDERS_SESSION_KEY,
        ListKind::Wishlist.session_key(),
        ListKind::Compare.session_key(),
    ] {
        session.forget(key);
    }
    keep_session();
    session.regenerate()
}

/// Whether the session says a customer signed in (not yet checked against the account).
pub fn claims_customer(session: &Session) -> bool {
    session.has(CUSTOMER_SESSION_KEY)
}

/// The customer signed in to `session`, when their account is still active and has the password they signed in with;
/// otherwise the customer's part of the session is removed.
///
/// # Errors
///
/// Database or session failures; no valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub async fn signed_in(session: &Session) -> laravel::Result<Option<CustomerAccount>> {
    let Some(entry) = session.get::<SignedIn>(CUSTOMER_SESSION_KEY) else {
        return Ok(None);
    };
    if let Some(account) = find_account(&entry.id).await?
        && account.is_active()
        && fingerprint_matches(&account, &entry.fingerprint)?
    {
        return Ok(Some(account));
    }
    tracing::info!(customer = %entry.id, "customer signed out: account locked, deleted or password changed");
    close(session)?;
    Ok(None)
}
