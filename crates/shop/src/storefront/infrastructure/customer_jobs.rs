//! Messages about a customer's account, sent by the queue (ADR-storefront-customer-mail decision 5). Looking the
//! account up happens here too, so a request about an address answers as fast whether or not it has an account.
// @aidlc-unit storefront
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-story US-LW-password-change-revokes-api-sessions
// @aidlc-adr ADR-storefront-customer-mail
// @aidlc-adr ADR-storefront-customer-credentials

use gp247_core::compat_foundation::application::outbound;
use gp247_core::kernel::{Locale, StoreId};
use gp247_front::seo::application::urls::store_base_url;
use laravel::queue::{Attempt, Queueable, job};

use super::routes;
use crate::storefront::application::customer_auth::account::{CustomerAccount, find_account};
use crate::storefront::application::customer_auth::{password_reset, verification};
use crate::storefront::application::mail::{AccountMailKind, account_mail, mail_is_on, sends};

/// Setting of the welcome message.
const WELCOME: &str = "welcome_customer";

/// The store of `account` (the root store when its id is unreadable).
fn store_of(account: &CustomerAccount) -> StoreId {
    StoreId::parse(&account.store_id).unwrap_or_else(|_| StoreId::root())
}

/// `path` on the domain of the customer's own store. Accounts are shared by every store of the site: a link built from
/// the domain the request came through would hand its key to whoever controls any one of them.
async fn on_own_store(account: &CustomerAccount, path: &str) -> laravel::Result<String> {
    Ok(format!(
        "{}{path}",
        store_base_url(&store_of(account)).await?.trim_end_matches('/')
    ))
}

/// Sends a link to choose a new password, when the address has an account.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
#[derive(Clone, Queueable)]
pub struct SendResetLink {
    /// Address typed on the form.
    pub email: String,
    /// Language of the page.
    pub locale: Locale,
}

impl std::fmt::Debug for SendResetLink {
    /// Prints no address: it is personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("SendResetLink").finish_non_exhaustive()
    }
}

#[job(name = "shop.customer.reset_link", tries = 3, backoff = [10.seconds(), 1.minutes()])]
impl SendResetLink {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        // WHY the id: a worker that was killed may have made a link without sending it, and only that one may be replaced.
        let request = attempt.id().to_string();
        let Some((account, token)) = password_reset::issue(&self.email, &request, attempt.number() > 1).await? else {
            return Ok(());
        };
        let email = account.email.clone().unwrap_or_default();
        let sent = send_reset(&account, &email, &token, &self.locale).await;
        if sent.is_err() {
            // WHY: the next try (or the next request) must not be held back by a link nobody received.
            password_reset::withdraw(&email, &token).await?;
        }
        sent
    }
}

async fn send_reset(account: &CustomerAccount, email: &str, token: &str, locale: &Locale) -> laravel::Result<()> {
    let url = on_own_store(account, &routes::reset_path(token, locale)).await?;
    let letter = account_mail(
        AccountMailKind::Reset,
        &store_of(account),
        locale,
        &account.name(),
        url,
        password_reset::LIFETIME_MINUTES,
    )
    .await?;
    outbound::to(&store_of(account), email).await?.send(letter).await?;
    Ok(())
}

/// Sends a link confirming the address of a customer who has not confirmed it yet.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
#[derive(Debug, Clone, Queueable)]
pub struct SendVerificationLink {
    /// Customer id.
    pub customer_id: String,
    /// Language of the page.
    pub locale: Locale,
}

#[job(name = "shop.customer.verification_link", tries = 3, backoff = [10.seconds(), 1.minutes()])]
impl SendVerificationLink {
    async fn handle(self) -> laravel::Result<()> {
        let Some(account) = find_account(&self.customer_id)
            .await?
            .filter(|account| !account.verified)
        else {
            return Ok(());
        };
        let (Some(email), Some(link)) = (account.email.clone(), verification::link(&account)?) else {
            return Ok(());
        };
        let url = on_own_store(&account, &routes::verification_path(&link, &self.locale)).await?;
        let letter = account_mail(
            AccountMailKind::Verify,
            &store_of(&account),
            &self.locale,
            &account.name(),
            url,
            verification::LIFETIME_MINUTES,
        )
        .await?;
        outbound::to(&store_of(&account), email.as_str())
            .await?
            .send(letter)
            .await?;
        Ok(())
    }
}

/// Welcomes a customer who just registered, when the store says so.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
#[derive(Debug, Clone, Queueable)]
pub struct SendWelcome {
    /// Customer id.
    pub customer_id: String,
    /// Language of the page.
    pub locale: Locale,
}

#[job(name = "shop.customer.welcome", tries = 3, backoff = [10.seconds(), 1.minutes()])]
impl SendWelcome {
    async fn handle(self) -> laravel::Result<()> {
        let Some(account) = find_account(&self.customer_id).await? else {
            return Ok(());
        };
        let store = store_of(&account);
        let Some(email) = account.email.clone().filter(|email| !email.is_empty()) else {
            return Ok(());
        };
        if !sends(&store, WELCOME).await? {
            return Ok(());
        }
        let url = on_own_store(&account, &routes::account_path(&self.locale)).await?;
        let letter = account_mail(AccountMailKind::Welcome, &store, &self.locale, &account.name(), url, 0).await?;
        outbound::to(&store, email.as_str()).await?.send(letter).await?;
        Ok(())
    }
}

/// Queues the messages a new customer gets from their store.
///
/// # Errors
///
/// Queue or database failures.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn greet(account: &CustomerAccount, locale: &Locale) -> laravel::Result<()> {
    let store = store_of(account);
    if !mail_is_on(&store).await? {
        return Ok(());
    }
    SendWelcome {
        customer_id: account.id.clone(),
        locale: locale.clone(),
    }
    .dispatch()
    .await?;
    if verification::must_confirm(account, &store).await? && verification::may_send(&account.id).await? {
        SendVerificationLink {
            customer_id: account.id.clone(),
            locale: locale.clone(),
        }
        .dispatch()
        .await?;
    }
    Ok(())
}
