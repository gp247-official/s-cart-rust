//! `/api/v2/front/orders/{id}` and `/member/orders/{id}`: what became of an order, and calling it off while nothing was paid. A
//! customer reads their own orders, a guest the one their code opens; any other order is not there.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-payment-status
// @aidlc-story US-api-commerce-cancel-unpaid-order

use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::gates::pace;
use crate::api_commerce::application::orders::ApiOrder;
use crate::api_commerce::application::owner::opens_order;
use crate::storefront::application::unpaid::cancel_by_shopper;
use crate::storefront::infrastructure::middleware::CurrentCustomer;

/// Header with the code of a guest's order.
const ACCESS: &str = "x-order-access";
/// Longest id of an order.
const ID_MAX: usize = 36;
/// The order is paid, in hand, or was not made by an application.
const NOT_CANCELLABLE: ApiFailure = ApiFailure::new(
    409,
    "order_not_cancellable",
    "Only an unpaid order placed through the app and not yet processed can be cancelled here",
);

/// Order `id` of whoever holds the code of `request`.
async fn of_guest(id: &str, request: &Request) -> laravel::Result<ApiOrder> {
    pace(request, None).await?;
    let not_found = || ApiFailure::NOT_FOUND.into_error();
    let code = request.header(ACCESS).unwrap_or_default();
    if id.len() > ID_MAX || !opens_order(id, code)? {
        return Err(not_found());
    }
    ApiOrder::find(id, None).await?.ok_or_else(not_found)
}

/// Order `id` of the customer signed in.
async fn of_customer(id: &str, request: &Request) -> laravel::Result<ApiOrder> {
    pace(request, None).await?;
    let account = request
        .extension::<CurrentCustomer>()
        .cloned()
        .unwrap_or_default()
        .account()?;
    ApiOrder::find(id, Some(&account.id))
        .await?
        .ok_or_else(|| ApiFailure::NOT_FOUND.into_error())
}

/// `order` and where its payment stands.
async fn told(order: &ApiOrder) -> laravel::Result<Response> {
    let kind = if order.is_hosted().await? { "hosted" } else { "none" };
    let data: Value = json!({
        "order": order.told(),
        "payment": { "type": kind, "status": order.payment() },
    });
    Ok(Json(json!({ "data": data }))
        .into_response()
        .with_header("cache-control", "private, no-store"))
}

/// Calls `order` off and tells how it stands then.
async fn cancel(order: ApiOrder) -> laravel::Result<Response> {
    if !cancel_by_shopper(&order.store(), &order.id).await? {
        return Err(NOT_CANCELLABLE.into_error());
    }
    let order = ApiOrder::find(&order.id, None)
        .await?
        .ok_or_else(|| ApiFailure::NOT_FOUND.into_error())?;
    told(&order).await
}

/// `GET /orders/{id}/payment` with the code of the order.
///
/// # Errors
///
/// `404`, `429`; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-payment-status
pub async fn guest_payment(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    told(&of_guest(&id, &request).await?).await
}

/// `GET /member/orders/{id}/payment`.
///
/// # Errors
///
/// `404`, `429`; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-payment-status
pub async fn member_payment(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    told(&of_customer(&id, &request).await?).await
}

/// `POST /orders/{id}/cancel` with the code of the order. Again, it changes nothing.
///
/// # Errors
///
/// `404`, `409 order_not_cancellable`, `429`; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cancel-unpaid-order
pub async fn guest_cancel(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    cancel(of_guest(&id, &request).await?).await
}

/// `POST /member/orders/{id}/cancel`. Again, it changes nothing.
///
/// # Errors
///
/// `404`, `409 order_not_cancellable`, `429`; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cancel-unpaid-order
pub async fn member_cancel(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    cancel(of_customer(&id, &request).await?).await
}
