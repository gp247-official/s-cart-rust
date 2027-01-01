//! Who may open which storefront page. [`ShopVisitorLayer`] recognizes the customer on every storefront request; the
//! other middleware guard groups of routes (ADR-storefront-customer-session-guard).
//!
//! WHY no framework shortcut here: `validate(authenticated)`, the `current_password` rule, `ignore = user` and a
//! `Throttle` without `.by(..)` fall back to the administrator signed in on the same browser when no customer is; the
//! storefront never uses them (checked by a test).
// @aidlc-unit storefront
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-adr ADR-storefront-customer-session-guard
// @aidlc-adr ADR-storefront-customer-credentials

use gp247_core::admin_shell::domain::login_throttle;
use gp247_core::compat_foundation::application::change_origin::ChangeOrigin;
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::kernel::StoreId;
use gp247_front::seo::application::head::current_request;
use gp247_front::storefront::application::context::page_locale;
use gp247_front::storefront::application::visitor::{Visitor, VisitorFuture, VisitorLayer, bind_visitor};
use laravel::auth::{Authenticate, RequestGuard};
use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::container::singleton;
use laravel::http::middleware::Throttle;
use laravel::http::{IntoResponse, Middleware, Next, Request, Response, middleware};
use laravel::prelude::*;

use super::routes::{account_url, login_url, verify_url};
use crate::compat_foundation::application::settings::{effective, is_on};
use crate::storefront::application::customer_auth::account::CustomerAccount;
use crate::storefront::application::customer_auth::remember::{REMEMBER_COOKIE, remembered};
use crate::storefront::application::customer_auth::session::{INTENDED_SESSION_KEY, signed_in};
use crate::storefront::application::customer_auth::sign_in::sign_in;
use crate::storefront::application::customer_auth::verification::must_confirm;
use crate::storefront::application::{cart, cart_store, product_lists};

/// Setting allowing orders without an account.
const GUESTS: &str = "shop_allow_guest";

/// The customer of the current request; `None` for a guest. Handlers take it as an argument.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
#[derive(Debug, Clone, Default)]
pub struct CurrentCustomer(pub Option<CustomerAccount>);

impl CurrentCustomer {
    /// The signed-in customer, for routes behind [`require_customer`].
    ///
    /// # Errors
    ///
    /// `401` when nobody is signed in (the route is missing its middleware).
    pub fn account(self) -> laravel::Result<CustomerAccount> {
        self.0.ok_or_else(|| {
            tracing::error!("a customer page was mounted without `require_customer`");
            laravel::abort(401)
        })
    }
}

impl<S: Send + Sync> FromRequestParts<S> for CurrentCustomer {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(parts.extensions.get::<Self>().cloned().unwrap_or_default())
    }
}

/// The customers' guard: the customer [`ShopVisitorLayer`] recognized. It lets the framework's request helpers see the
/// customer instead of the administrator.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
#[singleton]
pub struct CustomerGuard;

impl RequestGuard for CustomerGuard {
    type User = CustomerAccount;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<CustomerAccount>> {
        Ok(request
            .extension::<CurrentCustomer>()
            .and_then(|current| current.0.clone()))
    }
}

/// Recognizes the customer of every storefront request from the session or a remembered browser.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub struct ShopVisitorLayer;

impl VisitorLayer for ShopVisitorLayer {
    fn handle(&self, request: Request, next: Next) -> VisitorFuture<'_> {
        Box::pin(recognize(request, next))
    }
}

async fn recognize(mut request: Request, next: Next) -> laravel::Result<Response> {
    let session = request.session()?.clone();
    let mut account = signed_in(&session).await?;
    let mut forget_cookie = false;
    if account.is_none()
        && let Some(cookie) = request.cookie(REMEMBER_COOKIE)
    {
        account = remembered(&cookie).await?;
        match &account {
            Some(account) => {
                sign_in(&session, account).await?;
            }
            None => forget_cookie = true,
        }
    }
    request.extensions_mut().insert(CurrentCustomer(account.clone()));
    if let Some(account) = &account {
        ChangeOrigin::made_by("customer", &account.id);
        bind_visitor(&Visitor {
            name: account.name(),
            email: account.email.clone().unwrap_or_default(),
        });
    }
    let response = Authenticate::via::<CustomerGuard>()
        .optional()
        .handle(request, next)
        .await?;
    // WHY not over a cookie the request just set (signing in with "remember me").
    if forget_cookie && !sets_cookie(&response, REMEMBER_COOKIE) {
        return Ok(response.without_cookie(REMEMBER_COOKIE));
    }
    Ok(response)
}

/// Whether `response` already sets cookie `name`.
fn sets_cookie(response: &Response, name: &str) -> bool {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .any(|value| value.to_str().is_ok_and(|text| text.starts_with(&format!("{name}="))))
}

/// Sends the visitor to the page `target` names, in the language of the page they asked for: a page is redirected, a
/// script is told where to go.
async fn send_to(request: &Request, target: fn() -> String) -> laravel::Result<Response> {
    // WHY: no handler runs, and handlers are what binds the language links are made in.
    page_locale(request.session()?).await?;
    let target = target();
    if request.header("hx-request") == Some("true") {
        return Ok(Response::new("").with_status(401).with_header("hx-redirect", &target));
    }
    if request.expects_json() {
        return Ok(Json(serde_json::json!({ "ok": false, "redirect": target }))
            .into_response()
            .with_status(401));
    }
    Ok(Redirect::to(&target).status(303).into_response())
}

/// Store of the request.
fn store() -> StoreId {
    current_store().unwrap_or_else(StoreId::root)
}

/// Keeps the page a guest wanted, to open it after signing in. Only a page of this site: path and query, never an
/// address the visitor typed.
fn remember_destination(request: &Request) -> laravel::Result<()> {
    if *request.method() == laravel::http::Method::GET {
        // WHY the path as received: the route's own path has lost the language and the suffix of the page.
        let received = current_request().path;
        let path = if received.starts_with('/') {
            received
        } else {
            request.uri().path().to_string()
        };
        let query = request
            .uri()
            .query()
            .map(|query| format!("?{query}"))
            .unwrap_or_default();
        request.session()?.put(INTENDED_SESSION_KEY, format!("{path}{query}"));
    }
    Ok(())
}

/// Allows one client `per_minute` requests of `bucket`. The client's address is the key: left to itself the framework
/// would count an administrator signed in on the same browser.
///
/// # Errors
///
/// `429` past the limit; cache failures.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
#[middleware]
pub async fn limit_client(
    request: Request,
    next: Next,
    bucket: &'static str,
    per_minute: u32,
) -> laravel::Result<Response> {
    let client = login_throttle::client(&request.ip().to_string());
    Throttle::per_minute(per_minute)
        .bucket(bucket)
        .by(client)
        .handle(request, next)
        .await
}

/// Saves the cart, wish list and comparison list of a signed-in customer when the request changed them, so they are
/// there on their next visit. Signing in and out are outside this middleware: signing out empties the session, which
/// must not empty the saved lists.
///
/// # Errors
///
/// Database failures, after the session's lists already changed; the lists that could be saved are.
///
/// AI-DLC: unit storefront · story US-LW-004
#[middleware]
pub async fn save_changed_cart(request: Request, next: Next) -> laravel::Result<Response> {
    let customer = request
        .extension::<CurrentCustomer>()
        .and_then(|current| current.0.as_ref().map(|account| account.id.clone()));
    let Some(customer) = customer else {
        return Ok(next.run(request).await);
    };
    let session = request.session()?.clone();
    let before = cart::load(&session);
    let lists_before = product_lists::load_all(&session);
    let response = next.run(request).await;
    let after = cart::load(&session);
    // WHY every list is tried: a failed save must not leave the others unsaved; the first failure is reported.
    let mut saved = if after == before {
        Ok(())
    } else {
        cart_store::mirror(&customer, &before, &after).await
    };
    for (kind, list) in product_lists::load_all(&session) {
        if let Some(earlier) = lists_before.get(&kind).filter(|earlier| **earlier != list) {
            let outcome = product_lists::mirror(kind, &customer, earlier, &list).await;
            if let Err(error) = outcome {
                tracing::error!(%error, list = kind.key(), "a saved list could not be updated");
                saved = saved.and(Err(error));
            }
        }
    }
    saved.map(|()| response)
}

/// Lets signed-in customers through; a guest goes to the storefront's sign-in page and comes back afterwards.
///
/// # Errors
///
/// Session failures.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
#[middleware]
pub async fn require_customer(request: Request, next: Next) -> laravel::Result<Response> {
    let signed_in = request
        .extension::<CurrentCustomer>()
        .is_some_and(|current| current.0.is_some());
    if signed_in {
        return Ok(next.run(request).await);
    }
    remember_destination(&request)?;
    send_to(&request, login_url).await
}

/// Keeps signed-in customers away from the sign-in and register pages and their forms.
///
/// # Errors
///
/// Those of the route.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
#[middleware]
pub async fn guests_only(request: Request, next: Next) -> laravel::Result<Response> {
    let signed_in = request
        .extension::<CurrentCustomer>()
        .is_some_and(|current| current.0.is_some());
    if signed_in {
        return send_to(&request, account_url).await;
    }
    Ok(next.run(request).await)
}

/// Sends a signed-in customer who has not confirmed their address to the page asking for it; guests pass.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
#[middleware]
pub async fn require_confirmed_address(request: Request, next: Next) -> laravel::Result<Response> {
    let account = request
        .extension::<CurrentCustomer>()
        .and_then(|current| current.0.clone());
    if let Some(account) = account
        && must_confirm(&account, &store()).await?
    {
        return send_to(&request, verify_url).await;
    }
    Ok(next.run(request).await)
}

/// Lets a guest into the checkout only where the store allows ordering without an account (`shop_allow_guest`, on unless
/// switched off); elsewhere they sign in first and come back.
///
/// # Errors
///
/// Configuration or session failures.
///
/// AI-DLC: unit storefront · story US-LW-006
#[middleware]
pub async fn checkout_allowed(request: Request, next: Next) -> laravel::Result<Response> {
    let signed_in = request
        .extension::<CurrentCustomer>()
        .is_some_and(|current| current.0.is_some());
    if signed_in || guests_may_order(&store()).await? {
        return Ok(next.run(request).await);
    }
    remember_destination(&request)?;
    send_to(&request, login_url).await
}

/// Whether `store` takes orders from guests.
///
/// # Errors
///
/// Configuration failures.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn guests_may_order(store: &StoreId) -> laravel::Result<bool> {
    let values = effective(store).await?;
    Ok(!values.contains_key(GUESTS) || is_on(&values, GUESTS))
}
