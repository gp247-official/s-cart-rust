//! Changing where an order stands and how it is sent, and notes about it: through the services of the order screen, with the same
//! consequences.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-order-status-write
// @aidlc-story US-plugin-mcp-server-shipping-status-write
// @aidlc-story US-plugin-mcp-server-order-note-write

use gp247_core::kernel::StoreId;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::order::notes::add_note;
use gp247_shop::shop_admin::application::order::queries::StatusTable;
use gp247_shop::shop_admin::application::order::status::{change_shipping_status, change_status};
use gp247_shop::shop_admin::domain::order::OrderRule;
use gp247_shop::shop_admin::domain::order::status::{StockMove, is_locked, stock_move};
use laravel::db;
use serde_json::{Value, json};

use super::orders::StatusNames;
use super::{SOURCE, Told, ToolError, typed};
use crate::plugin_mcp_server::application::caller::Caller;
use crate::plugin_mcp_server::application::confirmations::Change;
use crate::plugin_mcp_server::domain::arguments::{Arguments, Refusal};

/// Longest note.
pub const NOTE_MAX: usize = 1000;
/// Longest remark about a change.
pub const REMARK_MAX: usize = 500;
const MOVED: &str = "The order was changed in the meantime. Nothing was changed now. Call again without confirm_code for a new preview.";

/// Where an order stands.
#[derive(Debug, db::FromRow)]
struct Standing {
    status: i32,
    shipping_status: i32,
    store_id: Option<String>,
    stock_returned: bool,
}

impl Standing {
    /// Order `id`, if the caller works on its store.
    async fn of(caller: &Caller, id: &str) -> Result<Self, ToolError> {
        let found = db::query!(
            "SELECT status, shipping_status, store_id, stock_returned_at IS NOT NULL AS stock_returned
             FROM gp247_shop_order WHERE id = {id}"
        )
        .select_one_as::<Self>()
        .await?;
        let only = caller.only_store();
        found
            .filter(|order| only.as_ref().is_none_or(|store| *store == order.store()))
            .ok_or_else(|| Refusal::not_found().into())
    }

    /// Its store.
    fn store(&self) -> StoreId {
        self.store_id
            .as_deref()
            .and_then(|store| StoreId::parse(store).ok())
            .unwrap_or_else(StoreId::root)
    }

    /// The context of a change of it by `caller`, with `remark`.
    fn context(&self, caller: &Caller, remark: String) -> WriteContext {
        WriteContext::admin(self.store(), caller.user.id.clone(), caller.store.is_root())
            .through(SOURCE)
            .saying(remark)
    }
}

/// The status `name` asked for, one of those of `table`.
fn target(sent: &Arguments, name: &str, names: &StatusNames, table: StatusTable) -> Result<i32, Refusal> {
    let asked = sent
        .whole(name, 0, i64::from(i32::MAX))?
        .and_then(|id| i32::try_from(id).ok())
        .ok_or_else(|| Refusal(format!("{name} is required.")))?;
    if names.has(table, asked) {
        Ok(asked)
    } else {
        Err(Refusal(format!(
            "Status {asked} does not exist. store_info tells the status ids."
        )))
    }
}

/// Why `rule` keeps an order from changing.
fn why(rule: &OrderRule) -> Refusal {
    Refusal(
        match rule {
            OrderRule::UnknownStatus => "This status does not exist any more. Nothing was changed.",
            OrderRule::ReopenBlockedStock => {
                "There is not enough stock to take the canceled order up again. Nothing was changed."
            }
            _ => "The order cannot be changed this way. Nothing was changed.",
        }
        .to_owned(),
    )
}

/// Changes the status of an order, in two steps.
///
/// # Errors
///
/// A parameter that cannot be meant, no such order, a code that does not confirm the change, an order that changed since the preview,
/// not enough stock to take it up again; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-order-status-write
pub async fn update_status(caller: &Caller, sent: &Arguments) -> Told {
    let (table, id) = (StatusTable::Order, sent.needed("order_id", 64)?);
    let names = StatusNames::load().await?;
    let (new, remark) = (target(sent, "status", &names, table)?, typed(sent, "note", REMARK_MAX)?);
    let order = Standing::of(caller, &id).await?;
    let old = order.status;
    if old == new {
        return Ok(unchanged(&id, "status", names.told(table, new)));
    }
    let stock = stock_move(old, new);
    let change = Change {
        tool: "update_order_status",
        // WHY the status it has: the user agreed to what a change of that status does to the stock.
        terms: json!({ "order_id": id, "from": old, "to": new, "note": remark }),
        preview: json!({
            "order_id": id,
            "from": names.told(table, old),
            "to": names.told(table, new),
            "locked": is_locked(old),
            "restock": stock == StockMove::ReturnToStock && !order.stock_returned,
            "takes_stock_back": stock == StockMove::TakeBack && order.stock_returned,
            "note": remark,
        }),
        caller,
    };
    if let Some(preview) = change.confirmed(sent).await? {
        return Ok(preview);
    }
    let context = order.context(caller, remark);
    let outcome = db::transaction(async |_| {
        if standing_now(&id).await?.is_none_or(|(status, _)| status != old) {
            return Ok(Err(Refusal(MOVED.to_owned())));
        }
        Ok(change_status(&context, &id, new, None)
            .await?
            .map(|_| ())
            .map_err(|rule| why(&rule)))
    })
    .await?;
    outcome?;
    Ok(json!({ "applied": true, "order_id": id, "status": names.told(table, new) }))
}

/// Changes the shipping status of an order, in two steps.
///
/// # Errors
///
/// As [`update_status`].
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-shipping-status-write
pub async fn update_shipping(caller: &Caller, sent: &Arguments) -> Told {
    let (table, id) = (StatusTable::Shipping, sent.needed("order_id", 64)?);
    let names = StatusNames::load().await?;
    let new = target(sent, "shipping_status", &names, table)?;
    let remark = typed(sent, "note", REMARK_MAX)?;
    let order = Standing::of(caller, &id).await?;
    let old = order.shipping_status;
    if old == new {
        return Ok(unchanged(&id, "shipping_status", names.told(table, new)));
    }
    let change = Change {
        tool: "update_shipping_status",
        terms: json!({ "order_id": id, "from": old, "to": new, "note": remark }),
        preview: json!({ "order_id": id, "from": names.told(table, old), "to": names.told(table, new), "note": remark }),
        caller,
    };
    if let Some(preview) = change.confirmed(sent).await? {
        return Ok(preview);
    }
    let context = order.context(caller, remark);
    let outcome = db::transaction(async |_| {
        if standing_now(&id).await?.is_none_or(|(_, status)| status != old) {
            return Ok(Err(Refusal(MOVED.to_owned())));
        }
        Ok(change_shipping_status(&context, &id, new)
            .await?
            .map(|_| ())
            .map_err(|rule| why(&rule)))
    })
    .await?;
    outcome?;
    Ok(json!({ "applied": true, "order_id": id, "shipping_status": names.told(table, new) }))
}

/// The status and shipping status order `id` has, held until the transaction ends.
async fn standing_now(id: &str) -> laravel::Result<Option<(i32, i32)>> {
    db::query!("SELECT status, shipping_status FROM gp247_shop_order WHERE id = {id} FOR UPDATE")
        .select_one_as::<(i32, i32)>()
        .await
}

/// The answer when an order has the status `name` already: nothing to agree to, so no code either.
fn unchanged(id: &str, name: &str, status: Value) -> Value {
    json!({ "applied": false, "changed": false, "order_id": id, name: status })
}

/// Adds a note to the history of an order; at once, because it changes nothing else.
///
/// # Errors
///
/// A parameter that cannot be meant, no such order; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-order-note-write
pub async fn note(caller: &Caller, sent: &Arguments) -> Told {
    let id = sent.needed("order_id", 64)?;
    let text = typed(sent, "note", NOTE_MAX)?;
    if text.is_empty() {
        return Err(Refusal("note is required.".to_owned()).into());
    }
    let order = Standing::of(caller, &id).await?;
    add_note(&order.context(caller, String::new()), &id, &text).await?;
    Ok(json!({ "applied": true, "order_id": id, "note_length": text.chars().count() }))
}
