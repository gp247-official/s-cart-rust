//! The page of an order after it is placed (S07) and paying it again. An order is open to the browser that placed it and
//! to its customer; to anyone else it is simply not there. What was paid is read from the shop's own records, never from
//! what a gateway's return address says.
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-story US-LW-checkout-idempotency
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-story US-LW-commerce-tracking-events
// @aidlc-adr ADR-storefront-checkout-payment-methods
// @aidlc-adr ADR-storefront-place-order-web

use gp247_core::admin_shell::application::translator::translator;
use gp247_core::kernel::StoreId;
use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use gp247_front::storefront::application::context::{flash, page_locale};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use super::auth::see;
use crate::payment_request::application::gateway_flow::start_collect;
use crate::payment_request::application::records::find_request;
use crate::payment_request::application::service::PaymentContext;
use crate::payment_request::domain::rules::PaymentRule;
use crate::shop_admin::application::order::place::request_again;
use crate::shop_admin::application::order::placed::{claim_purchase, unclaim_purchase};
use crate::shop_admin::domain::order::status::is_called_off;
use crate::storefront::application::checkout::draft::placed_here;
use crate::storefront::application::customer_orders::{Payability, payability};
use crate::storefront::application::order_view::{OrderView, order_view};
use crate::storefront::infrastructure::forms::Posted;
use crate::storefront::infrastructure::middleware::CurrentCustomer;
use crate::storefront::infrastructure::respond::{ScreenSpec, prepare, private_screen};
use crate::storefront::infrastructure::routes;

/// Longest order id there is.
const ID_MAX: usize = 36;
/// Seconds between two looks at an order waiting for its gateway.
const LOOK_AGAIN_SECONDS: u32 = 10;
/// Times the page looks again by itself.
const LOOKS: u32 = 18;

/// Address of the page of order `id`.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
pub fn order_page_url(id: &str) -> String {
    let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    format!("{}?order={id}", routes::order_success_url())
}

/// Order `id`, when this visitor may open it.
async fn opened(session: &Session, customer: &CurrentCustomer, id: &str) -> laravel::Result<OrderView> {
    let not_found = || laravel::abort(404);
    if id.is_empty() || id.len() > ID_MAX || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(not_found());
    }
    let order = order_view(id, &translator().await?).await?.ok_or_else(not_found)?;
    let own = customer
        .0
        .as_ref()
        .is_some_and(|account| account.id == order.customer_id);
    if own || placed_here(session, id) {
        Ok(order)
    } else {
        Err(not_found())
    }
}

/// `order` as the screens receive it, with what can still be done with it.
///
/// # Errors
///
/// Serialization failures.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub(super) fn order_json(order: &OrderView, pay: Payability) -> laravel::Result<Value> {
    let mut view = serde_json::to_value(order)?;
    if let Value::Object(fields) = &mut view {
        fields.insert("can_pay".into(), json!(pay.can_pay));
        fields.insert("awaiting".into(), json!(pay.awaiting));
        fields.insert("pay_url".into(), json!(routes::order_pay_url()));
    }
    Ok(view)
}

/// What the page of `order` is called: an order called off or not paid is no success.
fn title_of(order: &OrderView, pay: Payability) -> &'static str {
    if is_called_off(order.status.id) {
        "checkout.canceled_title"
    } else if pay.unpaid && !pay.awaiting {
        "checkout.unpaid_title"
    } else {
        "checkout.success_title"
    }
}

/// The `purchase` event of `order` (its own currency and figures, no personal data).
fn purchase(order: &OrderView) -> Value {
    let figure = |code: &str| {
        order
            .totals
            .iter()
            .find(|row| row.code == code)
            .map_or_else(|| "0".to_string(), |row| row.value.clone())
    };
    let items: Vec<Value> = order
        .items
        .iter()
        .map(|item| json!({ "id": item.id, "sku": item.sku, "name": item.name, "price": item.unit_price, "qty": item.qty }))
        .collect();
    json!({
        "event": "purchase",
        "transaction_id": order.id,
        "currency": order.currency,
        "value": figure("total"),
        "tax": figure("tax"),
        "shipping": figure("shipping"),
        "items": items,
    })
}

/// Query of the order page.
#[laravel::query]
pub struct OrderQuery {
    /// Order id.
    order: Option<String>,
    /// Times the page has looked again.
    look: Option<u32>,
}

/// The page of an order just placed.
///
/// # Errors
///
/// `404` for an order this visitor may not open; database failures.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn success(
    session: Session,
    customer: CurrentCustomer,
    Query(query): Query<OrderQuery>,
) -> laravel::Result<Response> {
    let mut shop = prepare(ScreenId::OrderSuccess, &session).await?;
    let id = query.order.unwrap_or_default();
    let order = opened(&session, &customer, &id).await?;
    let pay = payability(&order).await?;
    let reported = claim_purchase(&order.id).await?;
    if reported {
        shop.page.common.commerce_events.push(purchase(&order));
    }
    let spec = ScreenSpec {
        screen: ScreenId::OrderSuccess,
        title: shop.t(title_of(&order, pay)).await,
        route: "order.success",
        url: routes::order_success_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    let own = Map::from_iter([("orderInfo".to_string(), order_json(&order, pay)?)]);
    let response = match private_screen(shop, spec, own).await {
        Ok(response) => response,
        Err(error) => {
            // WHY: the sale was not told to anybody; the next time the page opens, it is.
            if reported {
                unclaim_purchase(&order.id).await?;
            }
            return Err(error);
        }
    };
    let look = query.look.unwrap_or_default();
    if pay.awaiting && look < LOOKS {
        // WHY a header: the page follows the gateway's confirmation without any script, and stops after a while.
        let again = format!(
            "{LOOK_AGAIN_SECONDS}; url={}&look={}",
            order_page_url(&order.id),
            look + 1
        );
        return Ok(response.with_header("refresh", &again));
    }
    Ok(response)
}

/// Address of gateway `gateway` to pay request `request`, coming back to `page`.
async fn ask_gateway(request: i64, gateway: &str, page: &str) -> laravel::Result<Result<String, PaymentRule>> {
    let Some(row) = find_request(request, None).await? else {
        return Ok(Err(PaymentRule::NotPayable));
    };
    let opened = start_collect(&PaymentContext::load().await?, &row, gateway, page).await?;
    Ok(opened.map(|opened| opened.redirect_url))
}

/// Sends the shopper to gateway `gateway` for request `request`; back to the page of `order`, with the reason, when the
/// gateway cannot be reached: the order is placed and can be paid from there.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub(super) async fn go_to_gateway(
    session: &Session,
    request: i64,
    gateway: &str,
    order: &str,
) -> laravel::Result<Response> {
    let page = order_page_url(order);
    let refusal = match ask_gateway(request, gateway, &page).await {
        Ok(Ok(address)) => return Ok(see(&address)),
        Ok(Err(rule)) => rule,
        Err(error) => {
            laravel::report(error);
            PaymentRule::GatewayUnavailable
        }
    };
    let key = format!("front.payment_request.error_{}", refusal.code());
    flash(session, "error", translator().await?.get(&key, &[]));
    Ok(see(&page))
}

/// Pays an order again through the gateway it was placed with.
///
/// # Errors
///
/// `404` for an order this visitor may not open; database failures.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub async fn pay(session: Session, customer: CurrentCustomer, request: Request) -> laravel::Result<Response> {
    page_locale(&session).await?;
    let id = Posted::read(&request)?.text("order");
    let order = opened(&session, &customer, &id).await?;
    let refused = async |rule: PaymentRule| -> laravel::Result<Response> {
        let key = format!("front.payment_request.error_{}", rule.code());
        flash(&session, "error", translator().await?.get(&key, &[]));
        Ok(see(&order_page_url(&order.id)))
    };
    if !payability(&order).await?.can_pay {
        return refused(PaymentRule::NotPayable).await;
    }
    let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| StoreId::root());
    match request_again(&PaymentContext::load().await?, &store, &order).await? {
        Ok(open) => go_to_gateway(&session, open, &order.payment_key, &order.id).await,
        Err(()) => refused(PaymentRule::NotPayable).await,
    }
}
