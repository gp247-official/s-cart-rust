//! Reading an order for a write — locked, in the store the write is for — and appending to its history.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-audit-trail
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-order-service-layer

use gp247_core::kernel::{StoreId, UlidIdGenerator};
use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;

use crate::shop_admin::application::context::{Actor, WriteContext};

/// Prefix of order history ids (S-Cart PHP `ODH`).
pub const HISTORY_PREFIX: &str = "ODH";

/// The order row a write works on.
///
/// AI-DLC: unit shop-admin · story US-SADM-store-content-assignment
#[derive(Debug, Clone, PartialEq, Eq, db::FromRow)]
pub struct LockedOrder {
    /// Order id.
    pub id: String,
    /// Store of the order.
    pub store_id: String,
    /// Order status.
    pub status: i32,
    /// Payment status.
    pub payment_status: i32,
    /// Shipping status.
    pub shipping_status: i32,
    /// The goods are back in stock (`stock_returned_at` is set).
    pub stock_returned: bool,
    /// Customer id (`0` for a guest).
    pub customer_id: String,
    /// Order currency (empty on old orders).
    pub currency: String,
    /// Exchange rate of the order currency to the base currency.
    pub exchange_rate: Decimal,
    /// Document total.
    pub total: Decimal,
    /// Net money received.
    pub received: Decimal,
}

/// Locks order `id` of `store` for the rest of the transaction (`None` when it is not there).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-store-content-assignment
pub async fn lock_order(tx: &mut Transaction<'_>, store: &StoreId, id: &str) -> laravel::Result<Option<LockedOrder>> {
    let store = store.as_str();
    let rows = db::query!(
        tx,
        "SELECT id, COALESCE(store_id, '1') AS store_id, status, payment_status, shipping_status,
                (stock_returned_at IS NOT NULL) AS stock_returned, customer_id, currency,
                COALESCE(exchange_rate, 1) AS exchange_rate, COALESCE(total, 0) AS total, COALESCE(received, 0) AS received
         FROM gp247_shop_order WHERE id = {id} AND COALESCE(store_id, '1') = {store} FOR UPDATE"
    )
    .select_as::<LockedOrder>()
    .await?;
    Ok(rows.into_iter().next())
}

/// Id of the administrator of a write (`0` when not an administrator).
pub fn admin_of(context: &WriteContext) -> String {
    match &context.actor {
        Actor::Admin(id) if !id.is_empty() => id.clone(),
        _ => "0".to_string(),
    }
}

/// Appends one history line; returns its id.
///
/// # Errors
///
/// Database or id failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
pub async fn append_history(
    tx: &mut Transaction<'_>,
    order_id: &str,
    content: &str,
    admin_id: &str,
    order_status: i32,
) -> laravel::Result<String> {
    append_history_of(tx, order_id, content, (admin_id, "0"), order_status).await
}

/// [`append_history`] written by an administrator or a customer, `(admin id, customer id)` (`0`: not one).
///
/// # Errors
///
/// Database or id failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
pub async fn append_history_of(
    tx: &mut Transaction<'_>,
    order_id: &str,
    content: &str,
    (admin_id, customer_id): (&str, &str),
    order_status: i32,
) -> laravel::Result<String> {
    let id = UlidIdGenerator
        .next(HISTORY_PREFIX)
        .map_err(|e| laravel::Error::msg(e.to_string()))?
        .as_str()
        .to_string();
    db::query!(
        tx,
        "INSERT INTO gp247_shop_order_history (id, order_id, content, admin_id, customer_id, order_status_id, add_date)
         VALUES ({id}, {order_id}, {content}, {admin_id}, {customer_id}, {order_status}, (now() AT TIME ZONE 'UTC')::timestamp(0))"
    )
    .insert()
    .await?;
    Ok(id)
}

/// Whether `id` is a row of the order status table.
///
/// # Errors
///
/// Database failures.
pub async fn order_status_exists(id: i32) -> laravel::Result<bool> {
    Ok(
        db::query!("SELECT count(*) FROM gp247_shop_order_status WHERE id = {id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0)
            > 0,
    )
}

/// Keeps row `id` of the order status list until the transaction ends, so it cannot be deleted while an order takes it;
/// `false` when it is gone.
///
/// # Errors
///
/// Database failures.
pub async fn keep_order_status(tx: &mut Transaction<'_>, id: i32) -> laravel::Result<bool> {
    Ok(db::query!(
        tx,
        "SELECT 1 FROM gp247_shop_order_status WHERE id = {id} FOR KEY SHARE"
    )
    .scalar::<i32>()
    .await?
    .is_some())
}

/// As [`keep_order_status`] for the shipping status list.
///
/// # Errors
///
/// Database failures.
pub async fn keep_shipping_status(tx: &mut Transaction<'_>, id: i32) -> laravel::Result<bool> {
    Ok(db::query!(
        tx,
        "SELECT 1 FROM gp247_shop_shipping_status WHERE id = {id} FOR KEY SHARE"
    )
    .scalar::<i32>()
    .await?
    .is_some())
}

/// Whether `id` is a row of the shipping status table.
///
/// # Errors
///
/// Database failures.
pub async fn shipping_status_exists(id: i32) -> laravel::Result<bool> {
    Ok(
        db::query!("SELECT count(*) FROM gp247_shop_shipping_status WHERE id = {id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0)
            > 0,
    )
}
