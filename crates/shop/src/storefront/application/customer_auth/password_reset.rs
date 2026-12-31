//! Resetting a forgotten password (ADR-storefront-customer-credentials decisions 1 and 2): one token per address in
//! `gp247_shop_password_resets`, stored as a digest, good for an hour and for one use. Using it and changing the
//! password are one transaction. Nothing here tells a caller whether an address has an account.
// @aidlc-unit storefront
// @aidlc-story US-LW-password-change-revokes-api-sessions
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-adr ADR-storefront-customer-credentials

use gp247_core::compat_foundation::application::api::sessions::{self, ApiAudience, ApiOwner};
use gp247_core::compat_foundation::application::keyed_mac::keyed_mac;
use laravel::cache;
use laravel::db;
use laravel::hash::Password;
use laravel::rate_limit::{self, Limit};
use laravel::time::ToSpan;

use super::account::{CustomerAccount, find_account, find_by_email};
use crate::shop_admin::application::context::Actor;
use crate::shop_admin::application::customer::{chosen_password, store_password};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};

/// Minutes a link works.
pub const LIFETIME_MINUTES: i64 = 60;
/// Seconds between two links for one address.
pub const RESEND_SECONDS: i64 = 60;
/// How old a link somebody else asked for may be, in seconds, to do for a request that is answered late too: longer than
/// all tries of a job take, so that such a link was made while this request waited.
const ANSWERED_SECONDS: i64 = 300;
/// Links one address may be sent per hour, whoever asks.
const LINKS_PER_HOUR: u32 = 5;
/// Length of a token.
const TOKEN_LEN: usize = 64;
/// Purpose of the stored digest.
const PURPOSE: &str = "customer-reset";

/// Why a password was not reset.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResetRefusal {
    /// The link is wrong, used or expired, or is not for this address — one answer for all.
    Invalid,
    /// The new password is refused.
    Password(Vec<CatalogProblem>),
}

/// Digest of `token` for `email`, as stored.
fn digest(token: &str, email: &str) -> laravel::Result<String> {
    keyed_mac(PURPOSE, &[token, &email.trim().to_lowercase()])
}

/// Forgets the link made for `email` whose digest is `stored`, and no other.
async fn forget(email: &str, stored: &str) -> laravel::Result<()> {
    db::query!("DELETE FROM gp247_shop_password_resets WHERE lower(email) = lower({email}::text) AND token = {stored}")
        .delete()
        .await?;
    Ok(())
}

/// A new token for the customer owning `email`, replacing the one before; `None` when nobody owns it, too many were
/// asked for, or a new one is on its way already.
///
/// Parameters: `request` — names what the link answers, the same for every try; `again` — an earlier try did not come to
/// its end. The link it may have made without sending it is replaced; one the customer got for another request is kept.
///
/// # Errors
///
/// Database failures; no valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn issue(email: &str, request: &str, again: bool) -> laravel::Result<Option<(CustomerAccount, String)>> {
    let Some(account) = find_by_email(email).await? else {
        return Ok(None);
    };
    let address = account.email.clone().unwrap_or_default();
    let counter = format!("gp247-customer-reset|{}", account.id);
    // WHY not again: the request was counted when it was tried first, and nobody asked a second time.
    if !again
        && rate_limit::attempt(&counter, Limit::per_hour(LINKS_PER_HOUR))
            .await?
            .is_err()
    {
        tracing::warn!(customer = %account.id, "no reset link sent: too many were asked for");
        return Ok(None);
    }
    let token = laravel::str::random(TOKEN_LEN);
    let stored = digest(&token, &address)?;
    let made = format!("gp247-customer-reset-made|{request}");
    if again && let Some(unsent) = cache::get::<String>(&made).await? {
        forget(&address, &unsent).await?;
    }
    // WHY before the link exists: a worker can be killed at any moment, and the next one must know which link is its own.
    cache::put(&made, stored.clone(), 1.hours()).await?;
    let fresh = if again { ANSWERED_SECONDS } else { RESEND_SECONDS };
    let issued = db::transaction(async |_| {
        // WHY: the table has no unique key; without the lock two requests could leave two working tokens.
        db::query!("SELECT pg_advisory_xact_lock(hashtextextended('gp247-reset:' || lower({address}::text), 0))")
            .select()
            .await?;
        let recent = db::query!(
            "SELECT EXISTS (SELECT 1 FROM gp247_shop_password_resets WHERE lower(email) = lower({address}::text)
                AND created_at > (now() AT TIME ZONE 'UTC') - make_interval(secs => {fresh}::bigint))"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if recent {
            return Ok(false);
        }
        db::query!("DELETE FROM gp247_shop_password_resets WHERE lower(email) = lower({address}::text)")
            .delete()
            .await?;
        db::query!(
            "INSERT INTO gp247_shop_password_resets (email, token, created_at)
             VALUES ({address}, {stored}, (now() AT TIME ZONE 'UTC')::timestamp(0))"
        )
        .insert()
        .await?;
        Ok(true)
    })
    .await?;
    Ok(issued.then_some((account, token)))
}

/// Forgets `token` of `email` (its message could not be sent, so another request may be made at once).
///
/// # Errors
///
/// Database failures; no valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn withdraw(email: &str, token: &str) -> laravel::Result<()> {
    forget(email, &digest(token, email)?).await
}

/// Sets the password of the customer owning `email` when `token` is theirs, and uses the token up. Returns the account
/// as it is afterwards; a locked account gets its new password but stays locked.
///
/// # Errors
///
/// Outer: database failures; no valid `APP_KEY`. Inner: why nothing changed.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn reset(
    email: &str,
    token: &str,
    password: &Password,
    confirmation: &Password,
) -> laravel::Result<Result<CustomerAccount, ResetRefusal>> {
    let hash = match chosen_password(password, confirmation).await? {
        Ok(hash) => hash,
        Err(problems) => return Ok(Err(ResetRefusal::Password(problems))),
    };
    let wanted = digest(token, email)?;
    let address = email.trim();
    let changed = db::transaction(async |_| {
        let used = db::query!(
            "DELETE FROM gp247_shop_password_resets
             WHERE lower(email) = lower({address}::text) AND token = {wanted}
               AND created_at > (now() AT TIME ZONE 'UTC') - make_interval(mins => {LIFETIME_MINUTES}::int)"
        )
        .delete()
        .await?;
        if used == 0 {
            return Ok(None);
        }
        let Some(account) = find_by_email(address).await? else {
            return Ok(None);
        };
        store_password(&account.id, &hash, Actor::Shopper(Some(account.id.clone())), None).await?;
        Ok(Some(account.id))
    })
    .await?;
    match changed {
        Some(id) => Ok(find_account(&id).await?.ok_or(ResetRefusal::Invalid)),
        None => Ok(Err(ResetRefusal::Invalid)),
    }
}

/// Changes the password of `account`, who typed the current one. Returns the account with its new password, so the
/// caller can keep this browser signed in; every other one is signed out, and every application except the one of API
/// session `keep`.
///
/// # Errors
///
/// Outer: database failures. Inner: the refused fields.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn change(
    account: &CustomerAccount,
    password: &Password,
    confirmation: &Password,
    keep: Option<&str>,
) -> laravel::Result<Result<CustomerAccount, Vec<CatalogProblem>>> {
    let hash = match chosen_password(password, confirmation).await? {
        Ok(hash) => hash,
        Err(problems) => return Ok(Err(problems)),
    };
    let known = account.password.as_ref().map(|hash| hash.as_str().to_owned());
    let changed = db::transaction(async |_| {
        // WHY the session first: renewing its tokens locks it before it reads the password, and both must queue the same way.
        if let Some(session) = keep
            && !sessions::lock(ApiAudience::Customer, &account.id, session).await?
        {
            return Ok(false);
        }
        let id = account.id.as_str();
        let stored: Option<Option<String>> =
            db::query!("SELECT password FROM gp247_shop_customer WHERE id = {id}::text FOR UPDATE")
                .select_as()
                .await?
                .into_iter()
                .next();
        // WHY asked again: the owner may have reset the password since the current one was checked, to shut out the very
        // person asking.
        if stored.flatten() != known {
            return Ok(false);
        }
        store_password(&account.id, &hash, Actor::Shopper(Some(account.id.clone())), keep).await?;
        if let Some(session) = keep {
            let owner = ApiOwner {
                audience: ApiAudience::Customer,
                id: account.id.clone(),
                password_hash: hash.clone(),
            };
            sessions::keep(&owner, session).await?;
        }
        Ok(true)
    })
    .await?;
    if !changed {
        return Ok(Err(vec![CatalogProblem::new(
            "current_password",
            CatalogRule::Explained {
                key: "customer.password_old_notcorrect",
                count: None,
            },
        )]));
    }
    Ok(Ok(find_account(&account.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?))
}
