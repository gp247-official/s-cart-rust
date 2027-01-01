//! What a request about a cart passes besides the gates of the API: its own pace, and the owner's switch for ordering.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-cart-items
// @aidlc-story US-api-commerce-place-order
// @aidlc-story US-api-commerce-checkout-switch

use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::application::api::switches::{ApiState, ApiSwitch};
use gp247_core::compat_foundation::application::minute_counter::{MinuteCounter, until_next_minute};
use laravel::http::middleware::Throttle;
use laravel::http::{Next, Request, Response, middleware};

use crate::ShopConfig;
use crate::api_commerce::application::owner::CartOwner;
use crate::storefront::infrastructure::middleware::CurrentCustomer;

/// Switch of ordering through the API. It starts off, also on a site that is updated: no site opens another way to make orders by
/// itself.
pub const ORDERING: ApiSwitch = ApiSwitch {
    key: "api_v2_front_checkout",
    label: "admin.api_connection.switch_checkout",
    default: false,
};
/// The owner has not switched ordering on.
const ORDERING_OFF: ApiFailure = ApiFailure::new(
    403,
    "api_checkout_disabled",
    "Ordering through the API is switched off on this site",
);
/// Guests and networks counted within one minute.
const MAX_GUESTS: usize = 100_000;

/// Requests about carts of this minute. Customers are counted apart, so a flood of strangers never shuts one out.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-items
#[derive(Debug)]
pub struct CartRequests {
    customers: MinuteCounter<String>,
    guests: MinuteCounter<String>,
}

impl Default for CartRequests {
    fn default() -> Self {
        Self {
            customers: MinuteCounter::new(usize::MAX),
            guests: MinuteCounter::new(MAX_GUESTS),
        }
    }
}

/// Counts `request` for the customer, for the guest whose cart is `known` to be there, or for its network: a made-up token opens no
/// count of its own, and new carts come at the pace of a network.
///
/// # Errors
///
/// `429` past the limit.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-items
pub async fn pace(request: &Request, known: Option<&CartOwner>) -> laravel::Result<()> {
    let limit = laravel::config().section::<ShopConfig>().api_cart_throttle.max(1);
    let second = laravel::now().timestamp().as_second();
    let requests = laravel::resolve::<CartRequests>().await?;
    let left = match customer_of(request) {
        Some(id) => requests.customers.take(id, limit, second),
        None => {
            let who = known.map_or_else(|| request.ip_network().to_string(), CartOwner::identifier);
            requests.guests.take(who, limit, second)
        }
    };
    if left.is_none() {
        let wait = until_next_minute(second).to_string();
        return Err(ApiFailure::TOO_MANY.into_error().with_header("retry-after", wait));
    }
    Ok(())
}

/// Id of the customer signed in.
fn customer_of(request: &Request) -> Option<String> {
    let current = request.extension::<CurrentCustomer>()?;
    current.0.as_ref().map(|account| account.id.clone())
}

/// Limits how often a customer, or the network of guests, orders. WHY the network: a cart token costs nothing. Counted in the shared
/// cache, as every web process must know of them.
///
/// # Errors
///
/// `429`; cache failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-place-order
#[middleware]
pub async fn order_limit(request: Request, next: Next) -> laravel::Result<Response> {
    let limit = laravel::config().section::<ShopConfig>().api_checkout_throttle.max(1);
    let customer = request
        .extension::<CurrentCustomer>()
        .and_then(|current| current.0.as_ref());
    let who = customer.map_or_else(
        || request.ip_network().to_string(),
        |account| format!("customer:{}", account.id),
    );
    Throttle::per_minute(limit)
        .bucket("gp247-api-order")
        .by(who)
        .handle(request, next)
        .await
}

/// Lets an order through while the owner has ordering switched on.
///
/// # Errors
///
/// `403 api_checkout_disabled`; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-switch
#[middleware]
pub async fn ordering_on(request: Request, next: Next) -> laravel::Result<Response> {
    let on = match request.extension::<ApiState>() {
        Some(state) => state.is_on(ORDERING.key),
        None => ApiState::read().await?.is_on(ORDERING.key),
    };
    if !on {
        return Err(ORDERING_OFF.into_error());
    }
    Ok(next.run(request).await)
}
