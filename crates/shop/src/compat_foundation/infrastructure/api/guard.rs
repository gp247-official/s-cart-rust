//! Which customer a bearer token belongs to. The guard only recognizes: whether a route needs somebody signed in is up to
//! the route.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-session-management
// @aidlc-story US-CMP-api-token-lifetime
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-adr ADR-compat-foundation-api-token-model

use gp247_core::compat_foundation::application::api::sessions::{self, ApiAudience, ApiOwner};
use gp247_core::compat_foundation::infrastructure::api::guard::recognized;
use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::prelude::*;

use crate::storefront::application::customer_auth::account::{CustomerAccount, find_account};
use crate::storefront::infrastructure::middleware::CurrentCustomer;

impl From<&CustomerAccount> for ApiOwner {
    /// The customer as an owner of tokens.
    fn from(account: &CustomerAccount) -> Self {
        Self {
            audience: ApiAudience::Customer,
            id: account.id.clone(),
            password_hash: account
                .password
                .as_ref()
                .map(|hash| hash.as_str().to_owned())
                .unwrap_or_default(),
        }
    }
}

/// The customers' guard: an active account whose password is still the one the token was issued with.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
#[singleton]
pub struct CustomerApiGuard;

impl RequestGuard for CustomerApiGuard {
    type User = CustomerAccount;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<CustomerAccount>> {
        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };
        let Some(session) = sessions::find(ApiAudience::Customer, token).await? else {
            return Ok(None);
        };
        let Some(account) = find_account(&session.owner_id)
            .await?
            .filter(CustomerAccount::is_active)
        else {
            return Ok(None);
        };
        let owner = ApiOwner::from(&account);
        if !session.accepts(&owner)? {
            return Ok(None);
        }
        recognized(request, &session, owner).await;
        request.extensions_mut().insert(CurrentCustomer(Some(account.clone())));
        Ok(Some(account))
    }
}
