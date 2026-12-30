//! Cash on delivery a carrier settled reaches the order ledger (ADR-shop-admin-order-payment-ledger-seam decision 5,
//! integration shop-shipping ↔ shop-admin): the listener hands the settlement to a queued job, retried with backoff,
//! which writes one ledger line per `<carrier>:<tracking>` reference — a repeated settlement is skipped.
// @aidlc-unit shop-admin
// @aidlc-story US-shop-shipping-cod
// @aidlc-story US-SADM-order-payment-ledger
// @aidlc-adr ADR-shop-admin-order-payment-ledger-seam

use gp247_core::kernel::StoreId;
use laravel::db;
use laravel::event::{Event, listener};
use laravel::numeric::Decimal;
use laravel::queue::{Queueable, job};

use crate::shop_admin::application::order::ledger::{Entry, Source, record, tell_overpaid};
use crate::shop_admin::application::order::record::{append_history, lock_order};
use crate::shop_admin::domain::order::history::cod_excess;
use crate::shop_admin::domain::order::ledger::{EntryKind, check_amount, cod_split};
use crate::shop_shipping::application::events::ShipmentCodSettled;

/// Records one COD settlement in the order ledger.
///
/// AI-DLC: unit shop-admin · story US-shop-shipping-cod
#[derive(Debug, Clone, Queueable)]
pub struct RecordCodSettlement {
    /// Order id.
    pub order_id: String,
    /// Amount, order currency.
    pub amount: String,
    /// Carrier id.
    pub method: String,
    /// `<carrier>:<tracking>`.
    pub txn_id: String,
    /// Note of the line.
    pub note: String,
}

#[job(name = "shop.order.cod_settlement", tries = 5, backoff = [10.seconds(), 1.minutes(), 10.minutes()])]
impl RecordCodSettlement {
    async fn handle(self) -> laravel::Result<()> {
        record_settlement(&self).await
    }
}

/// Writes the settlement, at most what the order still owes: the rest is a warning in its history. An unknown order or
/// an unreadable amount is logged and dropped.
///
/// # Errors
///
/// Database failures (the job retries).
///
/// AI-DLC: unit shop-admin · story US-shop-shipping-cod
pub async fn record_settlement(settlement: &RecordCodSettlement) -> laravel::Result<()> {
    let Ok(amount) = settlement.amount.parse::<Decimal>() else {
        tracing::warn!(order = %settlement.order_id, "COD settlement with an unreadable amount dropped");
        return Ok(());
    };
    if check_amount(&amount).is_err() {
        tracing::warn!(order = %settlement.order_id, "COD settlement with an invalid amount dropped");
        return Ok(());
    }
    let order_id = settlement.order_id.clone();
    let store = db::query!("SELECT COALESCE(store_id, '1') FROM gp247_shop_order WHERE id = {order_id}")
        .scalar::<String>()
        .await?;
    let Some(store) = store else {
        tracing::warn!(order = %order_id, "COD settlement for an order that no longer exists dropped");
        return Ok(());
    };
    let store = StoreId::parse(&store).unwrap_or_else(|_| StoreId::root());
    let entry = |amount: Decimal| Entry {
        kind: EntryKind::Payment,
        amount,
        method: Some(settlement.method.clone()),
        reference: Some(settlement.txn_id.clone()),
        paid_at: None,
        note: Some(settlement.note.clone()),
        source: Source::Cod,
        history: None,
    };
    db::transaction(async |tx| {
        let Some(order) = lock_order(tx, &store, &order_id).await? else {
            return Ok(());
        };
        let reference = settlement.txn_id.as_str();
        let known = db::query!(
            tx,
            "SELECT 1 FROM gp247_shop_order_transaction WHERE gateway_transaction_id = {reference} LIMIT 1"
        )
        .scalar::<i32>()
        .await?;
        if known.is_some() {
            return Ok(());
        }
        // WHY again under the lock: money recorded since the carrier's event would make the order overpaid.
        let (recorded, excess) = cod_split(&amount, &order.total, &order.received);
        if recorded > Decimal::from(0) {
            record(tx, &order, &entry(recorded), "0").await?;
        }
        if excess > Decimal::from(0) {
            let content = cod_excess(&settlement.method, &excess.normalized().to_string(), &order.currency);
            append_history(tx, &order.id, &content, "0", order.status).await?;
            tell_overpaid(&order.id);
        }
        Ok(())
    })
    .await
}

/// Queues the ledger line of a COD settlement (delivered after the shipment's commit).
///
/// AI-DLC: unit shop-admin · story US-shop-shipping-cod
#[listener]
pub async fn queue_cod_settlement(event: Event<ShipmentCodSettled>) -> laravel::Result<()> {
    RecordCodSettlement {
        order_id: event.order_id.clone(),
        amount: event.amount.clone(),
        method: event.method.clone(),
        txn_id: event.txn_id.clone(),
        note: event.note.clone(),
    }
    .dispatch()
    .await?;
    Ok(())
}
