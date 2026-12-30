//! Checking what an administrator typed to sign in, for every channel that asks: the form of the admin area and the API.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-admin-login-throttle
// @aidlc-story US-CMP-api-login-throttle
// @aidlc-adr ADR-admin-shell-admin-authentication

use std::time::Duration;

use laravel::db;
use laravel::hash::{self, MAX_PASSWORD_BYTES, Password, PasswordHash};

use super::authentication::{LoginThrottle, password_matches};
use super::login_failures;
use super::password_policy::ADMIN_AUDIENCE;
use crate::admin_shell::domain::login_failure::Attempt;
use crate::admin_shell::domain::login_throttle;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::compat_foundation::infrastructure::provider::CoreConfig;

/// Why nobody was signed in.
///
/// AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInRefusal {
    /// The credentials sign nobody in: a wrong password, an unknown name and a locked account all read the same.
    Failed,
    /// Too many attempts; how long to wait.
    Throttled(Duration),
}

/// The active administrator `username` and `password` belong to.
///
/// Every attempt counts before the password is checked (per account + client, per client and per account, whichever channel
/// it comes from). A refused attempt is recorded, never with the password.
///
/// # Errors
///
/// Cache or database failures.
///
/// AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
pub async fn check_credentials(
    username: &str,
    password: &Password,
    ip: &str,
    user_agent: &str,
) -> laravel::Result<Result<AdminUser, SignInRefusal>> {
    let throttle = LoginThrottle::from_config(laravel::config().section::<CoreConfig>());
    // WHY without regard to case: the attempts are counted that way, so a name that only exists in another case would answer
    // differently from one that does not exist, and tell which names are real. Two accounts never differ by case alone.
    let account = account_named(username).await?;
    let subject = login_throttle::subject(account.as_ref().map(|account| account.id.as_str()), username);
    let tried = Attempt {
        audience: ADMIN_AUDIENCE,
        identity: username,
        account_id: account.as_ref().map(|account| account.id.as_str()),
        ip,
        user_agent,
    };
    if let Err(refused) = throttle.attempt(ADMIN_AUDIENCE, &subject, ip).await? {
        tracing::warn!(%ip, "admin login refused: too many attempts");
        login_failures::record_throttled(&tried, &refused).await;
        return Ok(Err(SignInRefusal::Throttled(refused.wait)));
    }
    let matches = password_matches(password, account.as_ref().map(|account| &account.password)).await;
    // WHY the lock last: answering a locked account before its password was checked would tell which accounts exist.
    let Some(mut user) = account.clone().filter(|account| matches && account.is_active()) else {
        tracing::info!(%ip, known_account = account.is_some(), "admin login failed");
        login_failures::record_failed(&tried).await;
        return Ok(Err(SignInRefusal::Failed));
    };
    // WHY: clear the counters first, so a cache failure leaves the administrator signed out, not half in.
    throttle.succeeded(ADMIN_AUDIENCE, &subject, ip).await?;
    if hash::needs_rehash(&user.password) && password.as_str().len() <= MAX_PASSWORD_BYTES {
        // WHY before anything is issued: sessions and tokens belong to the hash stored now.
        user.password = hash_again(&user, password).await?;
    }
    Ok(Ok(user))
}

/// The administrator called `username`, whatever its case.
async fn account_named(username: &str) -> laravel::Result<Option<AdminUser>> {
    let id = db::query!("SELECT id FROM gp247_admin_user WHERE lower(username) = lower({username}::text) LIMIT 1")
        .scalar::<String>()
        .await?;
    match id {
        Some(id) => AdminUser::first_where(AdminUser::id.eq(&id)).await,
        None => Ok(None),
    }
}

/// Stores the password `user` just typed under a hash of the kind the site makes now, and returns it.
///
/// WHY only over the hash that was checked: the password may have been changed since, and the old one must not come back.
/// The session then belongs to a hash that is no longer stored, so it signs nobody in.
async fn hash_again(user: &AdminUser, password: &Password) -> laravel::Result<PasswordHash> {
    let hash = hash::make(password).await?;
    let (id, checked, new) = (&user.id, user.password.as_str(), hash.as_str());
    db::query!(
        "UPDATE gp247_admin_user SET password = {new}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {id} AND password = {checked}"
    )
    .update()
    .await?;
    Ok(hash)
}
