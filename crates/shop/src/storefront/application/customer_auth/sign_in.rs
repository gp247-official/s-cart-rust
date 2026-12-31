//! Signing customers in: one check for every attempt and one entry for every way in — the form, registering, resetting
//! a password, a remembered browser — so none of them skips joining the saved cart
//! (ADR-storefront-customer-session-guard decision 5).
// @aidlc-unit storefront
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-story US-LW-004
// @aidlc-story US-admin-shell-login-failure-log
// @aidlc-adr ADR-storefront-customer-session-guard

use gp247_core::admin_shell::application::authentication::{LoginThrottle, password_matches, wait_seconds};
use gp247_core::admin_shell::application::login_failures;
use gp247_core::admin_shell::domain::login_failure::Attempt;
use gp247_core::admin_shell::domain::login_throttle;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use laravel::db;
use laravel::hash::Password;
use laravel::prelude::Session;

use super::account::{CustomerAccount, find_by_email};
use super::session;
use crate::shop_admin::application::customer::PASSWORD_AUDIENCE;
use std::collections::BTreeMap;

use crate::storefront::application::{cart, cart_store, product_lists};
use crate::storefront::domain::product_list::ListKind;

/// Why an attempt was refused. A wrong password, an unknown address and a locked account are one answer.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInRefusal {
    /// The credentials sign nobody in.
    Failed,
    /// Too many attempts; try again after this many seconds.
    Throttled(u64),
}

/// Checks the credentials typed on the sign-in form. Every attempt counts before the password is checked, per account
/// and client, per client and per account, with the counters every sign-in channel of customers shares. A refused one is
/// recorded when the site records the failed sign-ins of customers.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub async fn attempt(
    email: &str,
    password: &Password,
    ip: &str,
    user_agent: &str,
) -> laravel::Result<Result<CustomerAccount, SignInRefusal>> {
    let throttle = LoginThrottle::from_config(laravel::config().section::<CoreConfig>());
    let account = find_by_email(email).await?;
    let subject = login_throttle::subject(account.as_ref().map(|account| account.id.as_str()), email);
    let account_id = account.as_ref().map(|account| account.id.clone());
    let tried = Attempt {
        audience: PASSWORD_AUDIENCE,
        identity: email,
        account_id: account_id.as_deref(),
        ip,
        user_agent,
    };
    if let Err(refused) = throttle.attempt(PASSWORD_AUDIENCE, &subject, ip).await? {
        tracing::warn!(%ip, "customer sign-in refused: too many attempts");
        login_failures::record_throttled(&tried, &refused).await;
        return Ok(Err(SignInRefusal::Throttled(wait_seconds(refused.wait))));
    }
    // A hash made with an old cost is not replaced here: a new one signs every device of the customer out.
    let stored = account.as_ref().and_then(|account| account.password.as_ref());
    let matches = password_matches(password, stored).await;
    // WHY the lock last: answering a locked account before its password was checked would tell which accounts exist.
    match account.filter(|account| matches && account.is_active()) {
        Some(account) => {
            throttle.succeeded(PASSWORD_AUDIENCE, &subject, ip).await?;
            Ok(Ok(account))
        }
        None => {
            tracing::info!(%ip, "customer sign-in failed");
            login_failures::record_failed(&tried).await;
            Ok(Err(SignInRefusal::Failed))
        }
    }
}

/// What guesses at the current password of customer `id` are counted under, apart from sign-ins: somebody at an open
/// browser must not lock its owner out of signing in.
fn guesses(id: &str) -> String {
    format!("change:{id}")
}

/// Counts a try at the current password of signed-in customer `id`; the seconds to wait when there were too many.
///
/// # Errors
///
/// Cache failures.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn may_guess(id: &str, ip: &str) -> laravel::Result<Result<(), u64>> {
    let throttle = LoginThrottle::from_config(laravel::config().section::<CoreConfig>());
    Ok(throttle
        .attempt(PASSWORD_AUDIENCE, &guesses(id), ip)
        .await?
        .map_err(|refused| wait_seconds(refused.wait)))
}

/// Forgets the tries counted for customer `id`, who typed the right password.
///
/// # Errors
///
/// Cache failures.
pub async fn guessed(id: &str, ip: &str) -> laravel::Result<()> {
    LoginThrottle::from_config(laravel::config().section::<CoreConfig>())
        .succeeded(PASSWORD_AUDIENCE, &guesses(id), ip)
        .await
}

/// Notes that customer `id` signed in now.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub async fn note_sign_in(id: &str) -> laravel::Result<()> {
    // WHY `updated_at` stays: signing in does not change the profile.
    db::query!(
        "UPDATE gp247_shop_customer SET last_login_at = (now() AT TIME ZONE 'UTC')::timestamp(0) WHERE id = {id}::text"
    )
    .update()
    .await?;
    Ok(())
}

/// What signing in left out of the joined lists.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// Cart lines no longer sold.
    pub cart: usize,
    /// Products of each wish or comparison list no longer sold or past the list's cap.
    pub lists: BTreeMap<ListKind, usize>,
}

/// Signs `account` in on this browser and joins the cart, wish list and comparison list it had saved with those of the
/// session, in one transaction. Returns what was left out.
///
/// # Errors
///
/// Database or session failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn sign_in(session: &Session, account: &CustomerAccount) -> laravel::Result<LeftOut> {
    if session::claims_customer(session) {
        // WHY: the cart of this session is then a copy of a saved one — of this customer (joining would double it) or
        // of another (joining would give it away).
        session::close(session)?;
    }
    // WHY before the session is opened: a failure here leaves a guest with their cart, not a customer whose next change
    // would overwrite the saved one.
    let (guest_cart, guest_lists, browser) = (cart::load(session), product_lists::load_all(session), session.id());
    let (joined, lists) = db::transaction(async |_| {
        // WHY boxed: the joins nest several transactions; kept inline their futures overflow a thread's stack.
        let cart = Box::pin(cart_store::join(&guest_cart, &browser, &account.id)).await?;
        let lists = Box::pin(product_lists::join(&guest_lists, &browser, &account.id)).await?;
        Ok((cart, lists))
    })
    .await?;
    session::open(session, account)?;
    cart::save(session, &joined.cart);
    for (kind, list) in &lists {
        product_lists::save(session, *kind, &list.list);
    }
    note_sign_in(&account.id).await?;
    tracing::info!(customer = %account.id, "customer signed in");
    Ok(LeftOut {
        cart: joined.left_out,
        lists: lists
            .iter()
            .filter(|(_, list)| list.left_out > 0)
            .map(|(kind, list)| (*kind, list.left_out))
            .collect(),
    })
}
