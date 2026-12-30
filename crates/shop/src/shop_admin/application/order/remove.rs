//! Deleting an order (ADR-shop-admin-order-lifecycle-guards decision 3, S-Cart PHP `ShopOrder::deleting`): refused
//! when money was recorded, the goods left or a shipment still runs; otherwise, in one transaction, a tombstone history
//! line, the stock back if it was not, the lines and total rows, then the order — the history and the ledger stay.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-delete-money-guard
// @aidlc-story US-SADM-order-cancel-restock
// @aidlc-story US-SADM-order-audit-trail
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards

use laravel::db::{self, Transaction};
use laravel::time::ToSpan;

use super::events::OrderDeleted;
use super::record::{admin_of, append_history, lock_order};
use super::status::order_lines;
use super::{OrderOutcome, refusal};
use crate::compat_foundation::application::stock::return_stock_of;
use crate::payment_request::application::gateway_flow::collect_started_at;
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::domain::order::OrderRule;
use crate::shop_admin::domain::order::guards::{DeleteFacts, delete_block};
use crate::shop_admin::domain::order::history::ORDER_DELETED;
use crate::shop_shipping::application::shipments::of_order;
use crate::shop_shipping::domain::status::ShipmentStatus;

/// How long a payment may still arrive after its payer was sent to a gateway.
const AT_GATEWAY_HOURS: i64 = 24;

/// Deletes order `order_id` of `context.store`.
///
/// # Errors
///
/// Outer: database failures, `404` for an order not in the store. Inner: [`OrderRule::DeleteBlocked`] with the reason.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-delete-money-guard
pub async fn delete_order(context: &WriteContext, order_id: &str) -> laravel::Result<OrderOutcome<()>> {
    let admin = admin_of(context);
    let store = context.store.clone();
    let result = db::transaction(async |tx| {
        let order = lock_order(tx, &store, order_id)
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let facts = DeleteFacts {
            received: order.received.clone(),
            ledger_lines: ledger_lines(tx, order_id).await?,
            shipping_status: order.shipping_status,
            active_shipments: running_shipments(order_id).await?,
            open_requests: open_requests(tx, order_id).await?,
            payer_at_gateway: payer_at_gateway(tx, order_id).await?,
        };
        if let Some(block) = delete_block(&facts) {
            return Err(laravel::Error::from(OrderRule::DeleteBlocked(block)));
        }
        append_history(tx, order_id, ORDER_DELETED, &admin, order.status).await?;
        if !order.stock_returned {
            return_stock_of(&order_lines(tx, order_id).await?).await?;
        }
        db::query!(tx, "DELETE FROM gp247_shop_order_detail WHERE order_id = {order_id}")
            .delete()
            .await?;
        db::query!(tx, "DELETE FROM gp247_shop_order_total WHERE order_id = {order_id}")
            .delete()
            .await?;
        db::query!(tx, "DELETE FROM gp247_shop_order WHERE id = {order_id}")
            .delete()
            .await?;
        OrderDeleted {
            id: order_id.to_string(),
        }
        .dispatch()
        .await?;
        Ok(())
    })
    .await;
    match result {
        Ok(()) => Ok(Ok(())),
        Err(error) => refusal(error),
    }
}

/// Ledger lines of the order, soft-deleted included.
async fn ledger_lines(tx: &mut Transaction<'_>, order_id: &str) -> laravel::Result<i64> {
    Ok(db::query!(
        tx,
        "SELECT count(*) FROM gp247_shop_order_transaction WHERE order_id = {order_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0))
}

/// Payment requests of the order still open (money could still arrive for it).
async fn open_requests(tx: &mut Transaction<'_>, order_id: &str) -> laravel::Result<i64> {
    Ok(db::query!(
        tx,
        "SELECT count(*) FROM gp247_payment_request
         WHERE subject_type = 'shop_order' AND subject_id = {order_id} AND status IN ('open', 'partially_settled')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0))
}

/// Whether somebody was sent to a gateway to pay the order within [`AT_GATEWAY_HOURS`], whatever became of the request: the
/// gateway may confirm the money later, and an order that is gone could not hold it.
async fn payer_at_gateway(tx: &mut Transaction<'_>, order_id: &str) -> laravel::Result<bool> {
    let requests: Vec<(Option<String>,)> = db::query!(
        tx,
        "SELECT metadata FROM gp247_payment_request
         WHERE subject_type = 'shop_order' AND subject_id = {order_id} AND direction = 'in'"
    )
    .select_as()
    .await?;
    let since = laravel::now().timestamp() - AT_GATEWAY_HOURS.hours();
    Ok(requests
        .iter()
        .any(|(metadata,)| collect_started_at(metadata.as_deref()).is_some_and(|sent| sent > since)))
}

/// Shipments of the order still running at a carrier (read through shop-shipping, DO10).
async fn running_shipments(order_id: &str) -> laravel::Result<i64> {
    let running = of_order(order_id)
        .await?
        .iter()
        .filter(|s| !ShipmentStatus::from_stored(&s.status).is_final())
        .count();
    Ok(i64::try_from(running).unwrap_or(i64::MAX))
}
