//! What an order tells beyond its own row: its lines and totals, and for those who ask its money and its history.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-CMP-api-include-relations
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use std::collections::HashMap;

use gp247_core::compat_foundation::application::api::reading::{Reader, Record, records};
use gp247_core::compat_foundation::application::api::resource::{Resource, Selection};
use laravel::db::{self, col};
use serde_json::{Value, json};

use super::resources::{HISTORY, ORDER_LINE, ORDER_TOTAL, TRANSACTION};
use crate::shop_shipping::application::rate_request::html_decode;
use crate::storefront::domain::search::document::strip_tags;

/// Works out the made fields and the includes of `orders`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-include-relations
pub async fn complete(reader: &Reader, orders: &mut [Record]) -> laravel::Result<()> {
    let chosen = &reader.query.selection;
    if chosen.wants("details") {
        add(reader, orders, "details", &ORDER_LINE, |rows| {
            rows.order_by(col("id").asc())
        })
        .await?;
    }
    if chosen.wants("totals") {
        add(reader, orders, "totals", &ORDER_TOTAL, |rows| {
            rows.order_by(col("sort").asc()).order_by(col("id").asc())
        })
        .await?;
    }
    if chosen.includes("transactions") {
        add(reader, orders, "transactions", &TRANSACTION, |rows| {
            rows.filter(col("deleted_at").is_null())
                .order_by(col("created_at").asc())
                .order_by(col("id").asc())
        })
        .await?;
    }
    if chosen.includes("histories") {
        add(reader, orders, "histories", &HISTORY, |rows| {
            rows.order_by(col("add_date").asc()).order_by(col("id").asc())
        })
        .await?;
    }
    Ok(())
}

/// Tells each order its records of `resource` as `name`, in the order `sorted` gives them.
async fn add(
    reader: &Reader,
    orders: &mut [Record],
    name: &str,
    resource: &Resource,
    sorted: impl FnOnce(db::Builder) -> db::Builder,
) -> laravel::Result<()> {
    let ids: Vec<&str> = orders.iter().map(Record::id).collect();
    let rows = sorted(db::table(resource.table).filter(col("order_id").is_in(&ids)));
    let selection: Selection = reader.query.selection.of(resource).reading("order_id");
    let mut by_order: HashMap<String, Vec<Value>> = HashMap::new();
    for mut record in records(resource, &selection, rows, &reader.locale).await? {
        if resource.kind == HISTORY.kind
            && let Some(content) = record.text("content")
        {
            let content = plain(content);
            record.set("content", json!(content));
        }
        by_order
            .entry(record.column("order_id")?)
            .or_default()
            .push(record.into_json());
    }
    for order in orders {
        let own = by_order.remove(order.id()).unwrap_or_default();
        order.set(name, json!(own));
    }
    Ok(())
}

/// A line of the history as plain text. It is stored as HTML for the admin screen, and an application must not have to know.
fn plain(content: &str) -> String {
    html_decode(&strip_tags(content)).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn history_is_told_without_markup() {
        assert_eq!(
            plain("Change <b>phone</b> from '&lt;1&gt;' to 'a&#039;b' "),
            "Change phone from '<1>' to 'a'b'"
        );
    }
}
