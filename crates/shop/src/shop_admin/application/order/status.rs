//! The one seam that changes the status of an order (ADR-shop-admin-order-status-durable-workflow decision 1, S-Cart PHP
//! `ShopOrder::changeStatus`): status, stock and history in one transaction with the order row locked (DO1), then the
//! plugin hooks after the commit in a durable workflow. Every caller goes through it — the admin screen, the refund of
//! a payment request, the checkout and the API.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-cancel-restock
// @aidlc-story US-shop-admin-order-side-effects-durable
// @aidlc-story US-SADM-003
// @aidlc-adr ADR-shop-admin-order-status-durable-workflow
// @aidlc-adr ADR-shop-admin-order-php-deviations

use gp247_core::kernel::StoreId;
use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;

use super::effects;
use super::events::OrderStatusChanged;
use super::hooks::{StatusChange, registered_order_hooks};
use super::record::{
    LockedOrder, admin_of, append_history, keep_order_status, keep_shipping_status, lock_order, order_status_exists,
    shipping_status_exists,
};
use super::settings::OrderSettings;
use super::{OrderOutcome, refusal};
use crate::compat_foundation::application::stock::{return_stock_of, take_stock_of};
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::domain::order::OrderRule;
use crate::shop_admin::domain::order::history::{field_change, through};
use crate::shop_admin::domain::order::status::{StockMove, settlement, stock_move};

/// What a status change did.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-cancel-restock
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusOutcome {
    /// The order already had that status: nothing was written.
    Unchanged,
    /// The status changed; its side effects run after the commit.
    Changed {
        /// History line of the change.
        history_id: String,
        /// Effect row of the side effects.
        effect_id: i64,
    },
}

/// Changes the status of order `order_id` of `context.store` to `new`; `note` replaces the default history text.
///
/// # Errors
///
/// Outer: database or queue failures, `404` for an order not in the store. Inner: [`OrderRule::UnknownStatus`],
/// [`OrderRule::ReopenBlockedStock`] (nothing written).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-cancel-restock
pub async fn change_status(
    context: &WriteContext,
    order_id: &str,
    new: i32,
    note: Option<&str>,
) -> laravel::Result<OrderOutcome<StatusOutcome>> {
    if !order_status_exists(new).await? {
        return Ok(Err(OrderRule::UnknownStatus));
    }
    let hooks = registered_order_hooks().await?.status_keys();
    let admin = admin_of(context);
    let store = context.store.clone();
    let result = db::transaction(async |tx| {
        let order = lock_order(tx, &store, order_id)
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let made = (!context.source.is_empty()).then(|| {
            let line = field_change("status", &order.status.to_string(), &new.to_string());
            through(line, context.source, &context.remark)
        });
        change_locked(tx, &order, new, note.or(made.as_deref()), &admin, hooks.clone()).await
    })
    .await;
    match result {
        Ok(outcome) => Ok(Ok(outcome)),
        Err(error) => refusal(error),
    }
}

/// The status change of an order already locked by the caller's transaction (a payment purpose refunding an order to
/// zero calls this from inside the movement's transaction).
///
/// # Errors
///
/// Database or queue failures; [`OrderRule::ReopenBlockedStock`] as the error, so the caller's transaction rolls back.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-cancel-restock
pub async fn change_locked(
    tx: &mut Transaction<'_>,
    order: &LockedOrder,
    new: i32,
    note: Option<&str>,
    admin: &str,
    hooks: Vec<String>,
) -> laravel::Result<StatusOutcome> {
    let old = order.status;
    if old == new {
        return Ok(StatusOutcome::Unchanged);
    }
    if !keep_order_status(tx, new).await? {
        return Err(laravel::Error::from(OrderRule::UnknownStatus));
    }
    let order_id = order.id.as_str();
    match stock_move(old, new) {
        StockMove::ReturnToStock if !order.stock_returned => {
            // WHY no check: a product deleted since the order has no stock to give back (S-Cart PHP skips it too).
            return_stock_of(&order_lines(tx, order_id).await?).await?;
            db::query!(
                tx,
                "UPDATE gp247_shop_order SET stock_returned_at = (now() AT TIME ZONE 'UTC')::timestamp(0) WHERE id = {order_id}"
            )
            .update()
            .await?;
        }
        StockMove::TakeBack if order.stock_returned => {
            let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| StoreId::root());
            let settings = OrderSettings::load(&store).await?.sale();
            let lines = existing_lines(tx, order_id).await?;
            if take_stock_of(&lines, &settings).await?.is_err() {
                return Err(laravel::Error::from(OrderRule::ReopenBlockedStock));
            }
            db::query!(
                tx,
                "UPDATE gp247_shop_order SET stock_returned_at = NULL WHERE id = {order_id}"
            )
            .update()
            .await?;
        }
        _ => {}
    }
    db::query!(
        tx,
        "UPDATE gp247_shop_order SET status = {new}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0) WHERE id = {order_id}"
    )
    .update()
    .await?;
    let content = note.map_or_else(
        || field_change("status", &old.to_string(), &new.to_string()),
        str::to_string,
    );
    let history_id = append_history(tx, order_id, &content, admin, new).await?;
    OrderStatusChanged {
        id: order_id.to_string(),
        field: "status",
        from: old,
        to: new,
    }
    .dispatch()
    .await?;
    let change = StatusChange {
        order_id: order_id.to_string(),
        store_id: order.store_id.clone(),
        old,
        new,
        settlement: settlement(old, new),
        event: String::new(),
    };
    let effect_id = effects::start(tx, change, &history_id, hooks).await?;
    Ok(StatusOutcome::Changed { history_id, effect_id })
}

/// Changes the shipping status by hand (S-Cart PHP `changeShippingStatus`): stock and the finalized lock are not
/// involved; a carrier sync later sets it again from the shipment.
///
/// # Errors
///
/// Outer: database failures, `404` for an order not in the store. Inner: [`OrderRule::UnknownStatus`].
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn change_shipping_status(
    context: &WriteContext,
    order_id: &str,
    new: i32,
) -> laravel::Result<OrderOutcome<bool>> {
    if !shipping_status_exists(new).await? {
        return Ok(Err(OrderRule::UnknownStatus));
    }
    let admin = admin_of(context);
    let store = context.store.clone();
    db::transaction(async |tx| {
        let order = lock_order(tx, &store, order_id)
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let old = order.shipping_status;
        if old == new {
            return Ok(Ok(false));
        }
        if !keep_shipping_status(tx, new).await? {
            return Ok(Err(OrderRule::UnknownStatus));
        }
        db::query!(
            tx,
            "UPDATE gp247_shop_order SET shipping_status = {new}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0) WHERE id = {order_id}"
        )
        .update()
        .await?;
        let content = through(
            field_change("shipping_status", &old.to_string(), &new.to_string()),
            context.source,
            &context.remark,
        );
        append_history(tx, order_id, &content, &admin, order.status).await?;
        OrderStatusChanged {
            id: order_id.to_string(),
            field: "shipping_status",
            from: old,
            to: new,
        }
        .dispatch()
        .await?;
        Ok(Ok(true))
    })
    .await
}

/// Products and quantities of the order lines.
pub(super) async fn order_lines(tx: &mut Transaction<'_>, order_id: &str) -> laravel::Result<Vec<(String, Decimal)>> {
    db::query!(
        tx,
        "SELECT product_id, qty FROM gp247_shop_order_detail WHERE order_id = {order_id} AND qty > 0 ORDER BY product_id, id"
    )
    .select_as()
    .await
}

/// [`order_lines`] whose product still exists.
async fn existing_lines(tx: &mut Transaction<'_>, order_id: &str) -> laravel::Result<Vec<(String, Decimal)>> {
    db::query!(
        tx,
        "SELECT d.product_id, d.qty FROM gp247_shop_order_detail d JOIN gp247_shop_product p ON p.id = d.product_id
         WHERE d.order_id = {order_id} AND d.qty > 0 ORDER BY d.product_id, d.id"
    )
    .select_as()
    .await
}
