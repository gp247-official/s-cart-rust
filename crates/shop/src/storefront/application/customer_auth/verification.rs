//! Confirming an e-mail address (ADR-storefront-customer-credentials decisions 4 and 5): a link good for an hour that
//! names the account and the address it had, signed with the application key and not tied to a host, so it works in any
//! browser without signing in and stops working when the address changes.
// @aidlc-unit storefront
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-adr ADR-storefront-customer-credentials

use gp247_core::compat_foundation::application::keyed_mac::{keyed_mac, keyed_mac_matches};
use gp247_core::kernel::StoreId;
use laravel::db;
use laravel::rate_limit::{self, Limit};

use super::account::{CustomerAccount, find_account};
use crate::compat_foundation::application::settings::{effective, is_on};
use crate::storefront::application::mail::MAIL_MODE;

/// Minutes a link works.
pub const LIFETIME_MINUTES: i64 = 60;
/// Links one customer may be sent per minute and per day: the address may be a stranger's.
const LINKS: [(&str, Limit); 2] = [("minute", Limit::per_minute(1)), ("day", Limit::per_day(10))];
/// Purpose of the address digest.
const ADDRESS: &str = "customer-verify-address";
/// Purpose of the signature.
const SIGNATURE: &str = "customer-verify";
/// Setting turning the confirmation on.
pub const SETTING: &str = "customer_verify";

/// The parts of a link: `/customer/email/verify/{id}/{token}?expires=…&signature=…`.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationLink {
    /// Customer id.
    pub id: String,
    /// Digest of the address.
    pub token: String,
    /// Unix time the link stops working.
    pub expires: i64,
    /// Signature of the three above.
    pub signature: String,
}

/// What opening a link did.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verification {
    /// The address is confirmed (now or before).
    Confirmed,
    /// The signature is wrong or the link is too old.
    Unauthorized,
    /// The address changed, the account is gone, or another customer is signed in.
    Invalid,
}

/// A link confirming the address of `account`; `None` for an account without one.
///
/// # Errors
///
/// No valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub fn link(account: &CustomerAccount) -> laravel::Result<Option<VerificationLink>> {
    let Some(email) = account.email.as_deref() else {
        return Ok(None);
    };
    let token = keyed_mac(ADDRESS, &[&account.id, &email.to_lowercase()])?;
    let expires = laravel::now().timestamp().as_second() + LIFETIME_MINUTES * 60;
    let signature = keyed_mac(SIGNATURE, &[&account.id, &token, &expires.to_string()])?;
    Ok(Some(VerificationLink {
        id: account.id.clone(),
        token,
        expires,
        signature,
    }))
}

/// Whether another link may be sent to `customer` now; counts it.
///
/// # Errors
///
/// Cache failures.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn may_send(customer: &str) -> laravel::Result<bool> {
    for (window, limit) in LINKS {
        let counter = format!("gp247-customer-verify|{window}|{customer}");
        if rate_limit::attempt(&counter, limit).await?.is_err() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Confirms the address `link` is about; `signed_in` is the customer signed in on this browser, if any. Nobody is
/// signed in by it.
///
/// # Errors
///
/// Database failures; no valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn confirm(link: &VerificationLink, signed_in: Option<&str>) -> laravel::Result<Verification> {
    let signed = keyed_mac_matches(
        SIGNATURE,
        &[&link.id, &link.token, &link.expires.to_string()],
        &link.signature,
    )?;
    if !signed || link.expires < laravel::now().timestamp().as_second() {
        return Ok(Verification::Unauthorized);
    }
    if signed_in.is_some_and(|id| id != link.id) {
        return Ok(Verification::Invalid);
    }
    let Some(account) = find_account(&link.id).await? else {
        return Ok(Verification::Invalid);
    };
    let Some(email) = account.email.as_deref() else {
        return Ok(Verification::Invalid);
    };
    if !keyed_mac_matches(ADDRESS, &[&account.id, &email.to_lowercase()], &link.token)? {
        return Ok(Verification::Invalid);
    }
    let id = account.id.as_str();
    db::query!(
        "UPDATE gp247_shop_customer SET email_verified_at = (now() AT TIME ZONE 'UTC')::timestamp(0),
             updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {id}::text AND email = {email}::text AND email_verified_at IS NULL"
    )
    .update()
    .await?;
    Ok(Verification::Confirmed)
}

/// Whether `store` asks customers to confirm their address. A store that sends no mail cannot ask: nobody could ever
/// confirm, so nobody is held back (a system check warns the owner).
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn asks_confirmation(store: &StoreId) -> laravel::Result<bool> {
    let values = effective(store).await?;
    Ok(is_on(&values, SETTING) && is_on(&values, MAIL_MODE))
}

/// Whether `account` still has to confirm its address before using its account or checking out in `store`.
///
/// # Errors
///
/// As [`asks_confirmation`].
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn must_confirm(account: &CustomerAccount, store: &StoreId) -> laravel::Result<bool> {
    Ok(!account.verified && account.email.is_some() && asks_confirmation(store).await?)
}
