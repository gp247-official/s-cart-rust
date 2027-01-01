//! What the site asks of its customers on every page, asked of applications as well: a store that is open, and a confirmed address.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-customer-email-verification
// @aidlc-story US-DEP-005

use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::application::store_state::StoreStates;
use laravel::http::{Next, Request, Response, middleware};

use crate::storefront::application::customer_auth::verification::must_confirm;
use crate::storefront::infrastructure::middleware::CurrentCustomer;
use crate::storefront::infrastructure::routes;

/// The owner has closed the store for a while.
const MAINTENANCE: ApiFailure = ApiFailure::new(503, "store_maintenance", "The store is closed for maintenance");
/// The customer must confirm their address of e-mail first, as on the site.
pub const NOT_VERIFIED: ApiFailure = ApiFailure::new(
    403,
    "email_not_verified",
    "Confirm the e-mail address of the account first",
);

/// Lets a request through while the store is open. Orders that were made stay within reach without this gate, as on the site.
///
/// # Errors
///
/// `503 store_maintenance`; the container.
///
/// AI-DLC: unit compat-foundation · story US-DEP-005
#[middleware]
pub async fn store_open(request: Request, next: Next) -> laravel::Result<Response> {
    must_be_open().await?;
    Ok(next.run(request).await)
}

/// Refuses while the store is closed.
///
/// # Errors
///
/// `503 store_maintenance`; the container.
///
/// AI-DLC: unit compat-foundation · story US-DEP-005
pub async fn must_be_open() -> laravel::Result<()> {
    let states = laravel::resolve::<StoreStates>().await?;
    if states.in_maintenance(&routes::store()).await {
        return Err(MAINTENANCE.into_error());
    }
    Ok(())
}

/// Lets a customer through whose address is confirmed, where the store asks for that; guests pass.
///
/// # Errors
///
/// `403 email_not_verified`; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-email-verification
#[middleware]
pub async fn confirmed_address(request: Request, next: Next) -> laravel::Result<Response> {
    let customer = request
        .extension::<CurrentCustomer>()
        .and_then(|current| current.0.clone());
    if let Some(account) = customer
        && must_confirm(&account, &routes::store()).await?
    {
        return Err(NOT_VERIFIED.into_error());
    }
    Ok(next.run(request).await)
}
