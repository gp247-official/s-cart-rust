//! The public payment link page (`GET|POST {shop_prefix}/pay/{token}`, S-Cart PHP `ShopPaymentRequestController`):
//! who is paid, how much is still owed, for what, until when, and the gateways the payer can choose. A wrong token,
//! a request to pay out and a request served by another store's domain all answer the same 404.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-public-pay-page
// @aidlc-adr ADR-payment-request-admin-and-pay-page

use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::kernel::store_id::StoreId;
use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use laravel::db;
use laravel::http::Response;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Map, json};

use crate::api_commerce::infrastructure::pay::{FROM_GATEWAY, application_of};
use crate::payment_request::application::currency::catalog;
use crate::payment_request::application::gateway_flow::{collect_started_at, start_collect};
use crate::payment_request::application::public_link::find_by_token;
use crate::payment_request::application::records::{RequestRow, now};
use crate::payment_request::application::service::{PaymentContext, store_of};
use crate::payment_request::domain::currency::round_amount;
use crate::payment_request::domain::link::{PayState, is_token_shape, pay_state, serving_store};
use crate::payment_request::domain::model::Direction;
use crate::shop_admin::application::order::purposes::ORDER_CHECKOUT;
use crate::storefront::application::checkout::draft::placed_here;
use crate::storefront::application::customer_orders::owns;
use crate::storefront::infrastructure::handlers::order::order_page_url;
use crate::storefront::infrastructure::middleware::CurrentCustomer;
use crate::storefront::infrastructure::respond::{ScreenSpec, prepare, private_screen};

/// Session key of the message shown after a failed attempt.
const ERROR_FLASH: &str = "payment_request_error";

/// Absolute URL of the payment link of `token`.
///
/// # Errors
///
/// When the route is not registered (storefront routes switched off).
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
pub fn link_url(token: &str) -> laravel::Result<String> {
    route!(show, token)
}

/// Whether the payment link page is served (storefront routes of the shop switched on).
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-link
pub fn link_page_available() -> bool {
    link_url("availability-check-token").is_ok()
}

/// The gateway the payer chose.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
#[laravel::input]
#[validate(anyone)]
pub struct PayForm {
    #[validate(required, max_length(32))]
    gateway: String,
}

/// Query of the page.
#[laravel::query]
pub struct PayQuery {
    /// [`FROM_GATEWAY`] for the payer of an application coming back from the gateway.
    back: Option<String>,
}

/// A gateway choice of the page.
#[derive(Serialize)]
struct GatewayChoice {
    key: String,
    title: String,
}

/// Whether the store has its own domain (`None`: unknown store).
async fn has_domain(store: &str) -> laravel::Result<Option<bool>> {
    #[derive(db::FromRow)]
    struct Row {
        domain: Option<String>,
    }
    let row = db::query!("SELECT domain FROM gp247_admin_store WHERE id = {store}")
        .select_one_as::<Row>()
        .await?;
    Ok(row.map(|r| r.domain.is_some_and(|d| !d.trim().is_empty())))
}

/// The request of `token` when this host may show it; `404` otherwise (one answer for every reason).
async fn payable_here(token: &str) -> laravel::Result<RequestRow> {
    let not_found = || laravel::abort(404);
    if !is_token_shape(token) {
        return Err(not_found());
    }
    let row = find_by_token(token).await?.ok_or_else(not_found)?;
    if row.direction != Direction::In.as_str() {
        return Err(not_found());
    }
    let host_store = current_store().unwrap_or_else(StoreId::root);
    let serving = serving_store(&row.store_id, StoreId::ROOT, has_domain(&row.store_id).await?);
    if serving != host_store.as_str() {
        return Err(not_found());
    }
    Ok(row)
}

/// Display name of `store`.
async fn store_name(store: &str) -> laravel::Result<String> {
    let title = db::query!(
        "SELECT COALESCE(NULLIF(d.name, ''), NULLIF(s.code, ''), s.id) FROM gp247_admin_store s
         LEFT JOIN gp247_admin_store_description d ON d.store_id = s.id
         WHERE s.id = {store} ORDER BY d.lang LIMIT 1"
    )
    .scalar::<String>()
    .await?;
    Ok(title.unwrap_or_default())
}

/// Translation of a state.
fn state_text(state: PayState, labels: &Translator) -> String {
    let key = match state {
        PayState::Settled => "front.payment_request.state_settled",
        PayState::Cancelled => "front.payment_request.state_cancelled",
        PayState::Expired => "front.payment_request.state_expired",
        PayState::Awaiting => "front.payment_request.state_awaiting",
        PayState::Payable => "front.payment_request.state_payable",
        PayState::Closed => "front.payment_request.state_closed",
    };
    labels.get(key, &[])
}

/// The page of `token`.
///
/// # Errors
///
/// `404` for a token this host may not show; database or rendering failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
pub async fn show(
    Params(token): Params<String>,
    Query(query): Query<PayQuery>,
    session: Session,
    customer: CurrentCustomer,
) -> laravel::Result<Response> {
    let row = payable_here(&token).await?;
    if query.back.as_deref() == Some(FROM_GATEWAY)
        && let Some(application) = application_of(&row)
    {
        return Ok(Redirect::to(application).status(303).into_response());
    }
    let shop = prepare(ScreenId::PaymentRequest, &session).await?;
    let labels = translator().await?;
    let context = PaymentContext::load().await?;
    let request = row.to_domain();
    let at = now();
    let settleable = context
        .purposes
        .payable(&request, &store_of(&row), &context.snapshot)
        .await;
    let state = pay_state(&request, settleable, collect_started_at(row.metadata.as_deref()), at);
    let gateways: Vec<GatewayChoice> = if state == PayState::Payable {
        context
            .gateways
            .collect_gateways(&request, &context.snapshot)
            .await
            .into_iter()
            .map(|g| GatewayChoice {
                title: labels.get(&g.label_key, &[]),
                key: g.key,
            })
            .collect()
    } else {
        Vec::new()
    };
    let amount = round_amount(&request.outstanding(), catalog().await?.precision(&row.currency)).to_string();
    let own = Map::from_iter([
        ("payee".to_string(), json!(store_name(&row.store_id).await?)),
        (
            "request".to_string(),
            json!({
                "description": row.description,
                "party_name": row.party_name,
                "amount": amount,
                "currency": row.currency,
                "expires_at": row.expires_at.map(|t| t.strftime("%Y-%m-%d %H:%M UTC").to_string()),
            }),
        ),
        ("state".to_string(), json!(state)),
        ("state_text".to_string(), json!(state_text(state, &labels))),
        ("gateways".to_string(), json!(gateways)),
        ("error".to_string(), json!(session.get::<String>(ERROR_FLASH))),
        ("pay_url".to_string(), json!(route!(collect, &token)?)),
        (
            "order_url".to_string(),
            json!(order_link(&session, &customer, &row).await?),
        ),
    ]);
    let spec = ScreenSpec {
        screen: ScreenId::PaymentRequest,
        title: labels.get("front.payment_request.title", &[]),
        route: "payment_request.pay",
        url: route!(show, &token)?,
        suffixed: false,
        trail: Vec::new(),
    };
    Ok(private_screen(shop, spec, own)
        .await?
        .with_header("referrer-policy", "no-referrer")
        .with_header("x-robots-tag", "noindex, nofollow"))
}

/// Page of the order `row` collects for, when this visitor may open it: the link alone does not show an order.
async fn order_link(
    session: &Session,
    customer: &CurrentCustomer,
    row: &RequestRow,
) -> laravel::Result<Option<String>> {
    let Some(order) = row.subject_id.as_deref().filter(|_| row.purpose == ORDER_CHECKOUT) else {
        return Ok(None);
    };
    let own = match &customer.0 {
        Some(account) => owns(&account.id, order).await?,
        None => false,
    };
    Ok((own || placed_here(session, order)).then(|| order_page_url(order)))
}

/// Starts paying `token` with the chosen gateway and sends the payer to it.
///
/// # Errors
///
/// `404` for a token this host may not show; database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
pub async fn collect(Params(token): Params<String>, Valid(form): Valid<PayForm>) -> laravel::Result<Redirect> {
    let row = payable_here(&token).await?;
    let labels = translator().await?;
    let context = PaymentContext::load().await?;
    let back = route!(show, &token)?;
    match start_collect(&context, &row, form.gateway.trim(), &back).await? {
        Ok(session) => Ok(Redirect::to(session.redirect_url).status(303)),
        Err(rule) => {
            let key = format!("front.payment_request.error_{}", rule.code());
            Ok(Redirect::to(back).status(303).with(ERROR_FLASH, labels.get(&key, &[])))
        }
    }
}
