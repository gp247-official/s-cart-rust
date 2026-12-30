//! The orders of one customer and what can still be done with one: the history, newest first, and whether an order can be
//! paid (again) through the gateway it was placed with (ADR-storefront-checkout-payment-methods decision 6).
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-adr ADR-storefront-checkout-payment-methods

use gp247_core::kernel::StoreId;
use laravel::db;
use laravel::numeric::Decimal;
use serde::Serialize;

use super::order_view::{OrderView, StatusView};
use crate::payment_request::application::gateway_flow::collect_started_at;
use crate::payment_request::application::records::{find_request, now};
use crate::payment_request::application::service::PaymentContext;
use crate::payment_request::domain::link::{PayState, pay_state};
use crate::shop_admin::application::order::place::open_request;
use crate::shop_admin::application::order::purposes::{ORDER_CHECKOUT, SUBJECT_ORDER};
use crate::shop_admin::application::order::queries::{OrderMoney, StatusTable, statuses};
use crate::shop_admin::domain::order::status::{is_called_off, is_locked};

/// Orders on one page of the history.
pub const ORDERS_PER_PAGE: u64 = 12;

/// Where the payment of an order stands for its customer.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Payability {
    /// The customer can be sent to the gateway.
    pub can_pay: bool,
    /// The customer was at the gateway lately and its confirmation is awaited.
    pub awaiting: bool,
    /// The order was to be paid at a gateway and still owes money, also when that gateway was switched off since.
    pub unpaid: bool,
}

/// Whether `order` can be paid through a gateway: it was placed to be paid that way and still is (the shop may have agreed
/// on cash since), is not finalized and owes money.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub async fn payability(order: &OrderView) -> laravel::Result<Payability> {
    if is_locked(order.status.id) || is_called_off(order.status.id) || order.owed <= Decimal::from(0) {
        return Ok(Payability::default());
    }
    let id = order.id.as_str();
    let by_gateway = db::query!(
        "SELECT EXISTS(SELECT 1 FROM gp247_payment_request
                       WHERE purpose = {ORDER_CHECKOUT} AND subject_type = {SUBJECT_ORDER} AND subject_id = {id})"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or_default();
    let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| StoreId::root());
    let context = PaymentContext::load().await?;
    if !by_gateway || !context.gateways.collects(&order.payment_key, &store, &context.snapshot) {
        return Ok(Payability {
            // WHY the open request: the shop closes it when it agrees on cash; one left open waits for a gateway that is gone.
            unpaid: by_gateway && open_request(id).await?.is_some(),
            ..Payability::default()
        });
    }
    let awaiting = match open_request(id).await? {
        Some(request) => find_request(request, None).await?.is_some_and(|row| {
            let sent = collect_started_at(row.metadata.as_deref());
            pay_state(&row.to_domain(), true, sent, now()) == PayState::Awaiting
        }),
        None => false,
    };
    Ok(Payability {
        can_pay: true,
        awaiting,
        unpaid: true,
    })
}

/// An order of the history.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrderRow {
    /// Order id.
    pub id: String,
    /// When it was placed.
    pub created_at: String,
    /// Order status.
    pub status: StatusView,
    /// Payment status.
    pub payment_status: StatusView,
    /// Total with the currency.
    pub total: String,
}

/// One page of the history.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderPage {
    /// Orders of the page.
    pub rows: Vec<OrderRow>,
    /// Orders in all.
    pub total: u64,
    /// The page shown (the last one when a later one was asked for).
    pub current: u64,
    /// Last page.
    pub last: u64,
}

/// Status `id` with its name among `names`; its number when the row is gone.
fn named(id: i32, names: &[(i32, String)]) -> StatusView {
    let name = names
        .iter()
        .find(|(known, _)| *known == id)
        .map_or_else(|| id.to_string(), |(_, name)| name.clone());
    StatusView { id, name }
}

/// Page `asked` of the orders of `customer`, on every store of the site, newest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn orders_of(customer: &str, asked: u64) -> laravel::Result<OrderPage> {
    let total = db::query!("SELECT COUNT(*) FROM gp247_shop_order WHERE customer_id = {customer}")
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
    let total = u64::try_from(total).unwrap_or_default();
    let last = total.div_ceil(ORDERS_PER_PAGE).max(1);
    let current = asked.clamp(1, last);
    let limit = i64::try_from(ORDERS_PER_PAGE)?;
    let offset = i64::try_from((current - 1) * ORDERS_PER_PAGE)?;
    let found: Vec<(String, String, i32, i32, String, Decimal)> = db::query!(
        "SELECT id, COALESCE(to_char(created_at, 'YYYY-MM-DD HH24:MI'), ''), status, payment_status, currency, COALESCE(total, 0)
         FROM gp247_shop_order WHERE customer_id = {customer}
         ORDER BY created_at DESC, id DESC LIMIT {limit} OFFSET {offset}"
    )
    .select_as()
    .await?;
    let (names, payments) = (
        statuses(StatusTable::Order).await?,
        statuses(StatusTable::Payment).await?,
    );
    let money = OrderMoney::load().await?;
    let rows = found
        .into_iter()
        .map(|(id, created_at, status, payment, currency, total)| OrderRow {
            id,
            created_at,
            status: named(status, &names),
            payment_status: named(payment, &payments),
            total: money.shown(&currency, &total, true),
        })
        .collect();
    Ok(OrderPage {
        rows,
        total,
        current,
        last,
    })
}

/// Whether order `id` is one of `customer`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn owns(customer: &str, id: &str) -> laravel::Result<bool> {
    Ok(
        db::query!("SELECT EXISTS(SELECT 1 FROM gp247_shop_order WHERE id = {id} AND customer_id = {customer})")
            .scalar::<bool>()
            .await?
            .unwrap_or_default(),
    )
}
