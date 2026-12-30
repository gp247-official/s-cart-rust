//! "Remember me" of customers: a cookie apart from the administrators', holding the account, its remember token and
//! the fingerprint of its password, so signing out, locking the account or changing the password ends it
//! (ADR-storefront-customer-session-guard decision 6). The web group encrypts cookies.
// @aidlc-unit storefront
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-adr ADR-storefront-customer-session-guard

use gp247_core::compat_foundation::application::keyed_mac::{keyed_mac, keyed_mac_matches};
use laravel::cookie::Cookie;
use laravel::db;
use serde::{Deserialize, Serialize};

use super::account::{CustomerAccount, find_account};
use super::session::{fingerprint, fingerprint_matches};

/// Name of the cookie.
pub const REMEMBER_COOKIE: &str = "gp247_customer_remember";
/// Length of a remember token.
const TOKEN_LEN: usize = 60;
/// Purpose of the token digest in the cookie.
const TOKEN_PURPOSE: &str = "customer-remember";

/// Content of the cookie.
#[derive(Debug, Serialize, Deserialize)]
struct Remembered {
    id: String,
    token: String,
    fingerprint: String,
}

/// Stores `token` as the remember token of customer `id` (`None` forgets every device); the profile is not touched.
async fn store_token(id: &str, token: Option<&str>) -> laravel::Result<()> {
    db::query!("UPDATE gp247_shop_customer SET remember_token = {token}::text WHERE id = {id}::text")
        .update()
        .await?;
    Ok(())
}

/// The cookie that signs `account` in again on this browser, for 400 days (as S-Cart PHP). The account keeps one
/// token, so other remembered devices stay remembered.
///
/// # Errors
///
/// Database failures; no valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub async fn remember(account: &CustomerAccount) -> laravel::Result<Cookie> {
    let token = match &account.remember_token {
        Some(token) => token.clone(),
        None => {
            let token = laravel::str::random(TOKEN_LEN);
            store_token(&account.id, Some(&token)).await?;
            token
        }
    };
    let value = serde_json::to_string(&Remembered {
        id: account.id.clone(),
        token: keyed_mac(TOKEN_PURPOSE, &[&token])?,
        fingerprint: fingerprint(account)?,
    })?;
    Ok(Cookie::new(REMEMBER_COOKIE, value).forever())
}

/// The customer the cookie `value` signs in; `None` when it is not theirs any more.
///
/// # Errors
///
/// Database failures; no valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub async fn remembered(value: &str) -> laravel::Result<Option<CustomerAccount>> {
    let Ok(cookie) = serde_json::from_str::<Remembered>(value) else {
        return Ok(None);
    };
    let Some(account) = find_account(&cookie.id).await?.filter(CustomerAccount::is_active) else {
        return Ok(None);
    };
    let Some(token) = account.remember_token.clone() else {
        return Ok(None);
    };
    let same = keyed_mac_matches(TOKEN_PURPOSE, &[&token], &cookie.token)?
        && fingerprint_matches(&account, &cookie.fingerprint)?;
    Ok(same.then_some(account))
}

/// Ends "remember me" on every device of `account` (signing out, as S-Cart PHP).
///
/// # Errors
///
/// Database failures.
pub async fn forget_devices(account: &CustomerAccount) -> laravel::Result<()> {
    store_token(&account.id, None).await
}
