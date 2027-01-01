//! Writes what happens in the shop to the event log, once it is saved. While the log is off the listeners read its switch and
//! do nothing more.
// @aidlc-unit api-sync
// @aidlc-story US-api-admin-write-shop-events
// @aidlc-story US-api-sync-event-record

use std::future::Future;

use gp247_core::api_sync::application::events::{NewEvent, is_recording, record};
use laravel::event::{Event, listener};

use crate::compat_foundation::application::stock::{StockMove, StockMoved};
use crate::shop_admin::application::customer::{CustomerCreated, CustomerUpdated};
use crate::shop_admin::application::events::{ProductChanged, ProductDeleted, StockChanged};
use crate::shop_admin::application::order::events::{OrderCreated, OrderPaymentStatusChanged, OrderStatusChanged};
use crate::shop_admin::application::sync_events;

/// Records what `read` finds, when the log is on. A failure is reported: what it tells of is saved already.
async fn tell(read: impl Future<Output = laravel::Result<Vec<NewEvent>>>) {
    if !is_recording().await {
        return;
    }
    match read.await {
        Ok(events) => record(events).await,
        Err(error) => laravel::report(error.context("events not recorded")),
    }
}

/// An order was created.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[listener]
pub async fn log_order_created(event: Event<OrderCreated>) {
    tell(sync_events::order_created(&event.id)).await;
}

/// The order or shipping status changed.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[listener]
pub async fn log_order_status(event: Event<OrderStatusChanged>) {
    tell(sync_events::order_status(&event.id, event.field, event.from, event.to)).await;
}

/// The payment status changed.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[listener]
pub async fn log_order_payment(event: Event<OrderPaymentStatusChanged>) {
    tell(sync_events::order_payment(&event.id, event.from, event.to)).await;
}

/// Orders moved stock.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[listener]
pub async fn log_stock_moved(event: Event<StockMoved>) {
    let moves = event.moves.iter().filter_map(sync_events::stock).collect();
    tell(async { Ok(moves) }).await;
}

/// An administrator set a stock.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[listener]
pub async fn log_stock_set(event: Event<StockChanged>) {
    let moved = StockMove {
        product_id: event.product_id.clone(),
        store_id: Some(event.store_id.clone()),
        delta: &event.after - &event.before,
        stock: event.after.clone(),
    };
    tell(async { Ok(sync_events::stock(&moved).into_iter().collect()) }).await;
}

/// A product was changed.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[listener]
pub async fn log_product_changed(event: Event<ProductChanged>) {
    let changed = sync_events::product_updated(&event.id, &event.store_id, &event.fields, event.status);
    tell(async { Ok(vec![changed]) }).await;
}

/// A product was deleted.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[listener]
pub async fn log_product_deleted(event: Event<ProductDeleted>) {
    let deleted = sync_events::product_deleted(&event.id, &event.store_id, &event.sku);
    tell(async { Ok(vec![deleted]) }).await;
}

/// A customer was created.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[listener]
pub async fn log_customer_created(event: Event<CustomerCreated>) {
    tell(sync_events::customer(&event.id, event.status, None)).await;
}

/// A customer was changed.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[listener]
pub async fn log_customer_updated(event: Event<CustomerUpdated>) {
    tell(sync_events::customer(&event.id, event.status, Some(&event.fields))).await;
}
