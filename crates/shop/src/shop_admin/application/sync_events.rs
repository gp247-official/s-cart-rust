//! What the shop tells the systems that follow it: the kinds of events, and what each says. Never a name, an address, an e-mail
//! or a phone number: whoever needs them reads the record, with the permission that takes.
// @aidlc-unit api-sync
// @aidlc-story US-api-admin-write-shop-events
// @aidlc-story US-api-sync-event-record

use gp247_core::api_sync::application::events::{NewEvent, event_types};
use gp247_core::api_sync::domain::event_type::EventType;
use gp247_core::compat_foundation::application::api::reading::json_number;
use laravel::config::Config;
use laravel::db;
use laravel::numeric::Decimal;
use serde_json::{Value, json};

use crate::compat_foundation::application::stock::StockMove;

const ORDER_CREATED: &str = "order.created";
const ORDER_STATUS: &str = "order.status_changed";
const ORDER_PAYMENT: &str = "order.payment_status_changed";
const STOCK: &str = "stock.changed";
const PRODUCT_UPDATED: &str = "product.updated";
const PRODUCT_DELETED: &str = "product.deleted";
const CUSTOMER_CREATED: &str = "customer.created";
const CUSTOMER_UPDATED: &str = "customer.updated";

/// The kinds, named and worded as in S-Cart PHP.
const KINDS: [EventType; 8] = [
    EventType {
        name: ORDER_CREATED,
        fields: &["status", "payment_status", "channel", "total", "currency"],
        screen: "order",
    },
    EventType {
        name: ORDER_STATUS,
        fields: &["field", "from", "to"],
        screen: "order",
    },
    EventType {
        name: ORDER_PAYMENT,
        fields: &["from", "to", "received", "balance"],
        screen: "order",
    },
    EventType {
        name: STOCK,
        fields: &["delta", "stock"],
        screen: "product",
    },
    EventType {
        name: PRODUCT_UPDATED,
        fields: &["fields", "status"],
        screen: "product",
    },
    EventType {
        name: PRODUCT_DELETED,
        fields: &["sku"],
        screen: "product",
    },
    EventType {
        name: CUSTOMER_CREATED,
        fields: &["status"],
        screen: "customer",
    },
    EventType {
        name: CUSTOMER_UPDATED,
        fields: &["fields", "status"],
        screen: "customer",
    },
];

/// Declares the kinds; runs in the shop provider's `config` hook.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
pub fn declare(config: &mut Config) {
    let kinds = event_types(config);
    for kind in KINDS {
        kinds.add(kind);
    }
}

/// An order, as far as its events tell of it.
#[derive(Debug, db::FromRow)]
struct OrderRow {
    store_id: String,
    status: i32,
    payment_status: i32,
    channel: Option<String>,
    total: Option<Decimal>,
    currency: Option<String>,
    received: Option<Decimal>,
    balance: Option<Decimal>,
}

/// Order `id` as it is now; `None` when it is gone.
async fn order(id: &str) -> laravel::Result<Option<OrderRow>> {
    let rows: Vec<OrderRow> = db::query!(
        "SELECT store_id, status, payment_status, channel, total, currency, received, balance FROM gp247_shop_order WHERE id = {id}"
    )
    .select_as()
    .await?;
    Ok(rows.into_iter().next())
}

/// An amount as JSON; nothing counts as zero.
fn amount(value: Option<&Decimal>) -> Value {
    value.map_or_else(|| json!(0), json_number)
}

/// Order `id` was created.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
pub async fn order_created(id: &str) -> laravel::Result<Vec<NewEvent>> {
    Ok(order(id).await?.map_or_else(Vec::new, |order| {
        let data = json!({
            "status": order.status,
            "payment_status": order.payment_status,
            "channel": order.channel,
            "total": amount(order.total.as_ref()),
            "currency": order.currency,
        });
        vec![about(ORDER_CREATED, id, Some(order.store_id), data)]
    }))
}

/// `field` of order `id` (`status` or `shipping_status`) went from `from` to `to`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
pub async fn order_status(id: &str, field: &str, from: i32, to: i32) -> laravel::Result<Vec<NewEvent>> {
    let store = order(id).await?.map(|order| order.store_id);
    let data = json!({ "field": field, "from": from, "to": to });
    Ok(vec![about(ORDER_STATUS, id, store, data)])
}

/// The payment status of order `id` went from `from` to `to`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
pub async fn order_payment(id: &str, from: i32, to: i32) -> laravel::Result<Vec<NewEvent>> {
    Ok(order(id).await?.map_or_else(Vec::new, |order| {
        let data = json!({
            "from": from,
            "to": to,
            "received": amount(order.received.as_ref()),
            "balance": amount(order.balance.as_ref()),
        });
        vec![about(ORDER_PAYMENT, id, Some(order.store_id), data)]
    }))
}

/// The stock of a product changed; nothing when it stayed the same.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
pub fn stock(moved: &StockMove) -> Option<NewEvent> {
    let data = json!({ "delta": json_number(&moved.delta), "stock": json_number(&moved.stock) });
    (moved.delta != Decimal::from(0)).then(|| about(STOCK, &moved.product_id, moved.store_id.clone(), data))
}

/// `fields` of product `id` of `store` changed.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
pub fn product_updated(id: &str, store: &str, fields: &[String], status: i64) -> NewEvent {
    let data = json!({ "fields": fields, "status": status });
    about(PRODUCT_UPDATED, id, Some(store.to_owned()), data)
}

/// Product `id` of `store` was deleted.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
pub fn product_deleted(id: &str, store: &str, sku: &str) -> NewEvent {
    about(PRODUCT_DELETED, id, Some(store.to_owned()), json!({ "sku": sku }))
}

/// Customer `id` was created, or `fields` of theirs changed.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
pub async fn customer(id: &str, status: i16, fields: Option<&[String]>) -> laravel::Result<Vec<NewEvent>> {
    let store = db::query!("SELECT store_id FROM gp247_shop_customer WHERE id = {id}::text")
        .scalar::<String>()
        .await?;
    Ok(vec![match fields {
        None => about(CUSTOMER_CREATED, id, store, json!({ "status": status })),
        Some(fields) => about(
            CUSTOMER_UPDATED,
            id,
            store,
            json!({ "fields": fields, "status": status }),
        ),
    }])
}

/// An event of `kind` about `subject`.
fn about(kind: &'static str, subject: &str, store: Option<String>, data: Value) -> NewEvent {
    NewEvent {
        kind,
        subject: subject.to_owned(),
        store,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp247_core::api_sync::domain::event_type::is_event_name;

    #[test]
    fn every_kind_has_a_good_name() {
        assert!(KINDS.iter().all(|kind| is_event_name(kind.name)));
    }

    #[test]
    fn a_stock_that_stayed_the_same_is_no_news() {
        let moved = |delta: i64| StockMove {
            product_id: "p".into(),
            store_id: None,
            delta: Decimal::from(delta),
            stock: Decimal::from(4),
        };
        assert_eq!(stock(&moved(0)), None);
        assert_eq!(stock(&moved(-2)).unwrap().data, json!({ "delta": -2, "stock": 4 }));
    }
}
