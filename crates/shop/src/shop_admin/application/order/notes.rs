//! Notes in the history of an order: what somebody outside the shop's screens did or learned about it.
// @aidlc-unit api-admin-write
// @aidlc-story US-api-admin-write-order-note

use laravel::db;

use super::record::{admin_of, append_history, lock_order};
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::domain::order::history::note;

/// Adds `text`, shown as it was typed, to the history of order `order_id` of `context.store`. The comment of the order stays.
///
/// # Errors
///
/// `404` for an order not in the store; database failures.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-order-note
pub async fn add_note(context: &WriteContext, order_id: &str, text: &str) -> laravel::Result<()> {
    let admin = admin_of(context);
    let content = note(text, context.source);
    db::transaction(async |tx| {
        let order = lock_order(tx, &context.store, order_id)
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        append_history(tx, order_id, &content, &admin, order.status).await?;
        Ok(())
    })
    .await
}
