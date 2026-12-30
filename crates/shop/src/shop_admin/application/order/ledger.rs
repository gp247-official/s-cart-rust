//! The one seam that writes money to an order (ADR-shop-admin-order-payment-ledger-seam decision 1, S-Cart PHP
//! `ShopOrder::recordPayment / recordRefund / recalcReceived`): one ledger line, written once per gateway reference
//! (a repeated webhook or COD settlement is skipped by the unique index), then `received`, `balance` and the payment
//! status derived again from the lines. Nothing else writes those columns. Money may be recorded on a finalized order.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-payment-ledger
// @aidlc-story US-SADM-money-sign-convention
// @aidlc-story US-SADM-payment-status-float-tolerance
// @aidlc-adr ADR-shop-admin-order-payment-ledger-seam
// @aidlc-adr ADR-shop-admin-order-php-deviations

use gp247_core::admin_shell::application::notices::{Notice, notify};
use gp247_core::admin_shell::domain::notice::NoticeText;
use gp247_core::kernel::StoreId;
use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;

use super::events::{ORDER_NOTICE, OrderPaymentStatusChanged};
use super::hooks::registered_order_hooks;
use super::placed;
use super::record::{LockedOrder, admin_of, append_history, lock_order};
use super::{OrderOutcome, refusal};
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::domain::order::OrderRule;
use crate::shop_admin::domain::order::history::{payment_recorded, refund_recorded};
use crate::shop_admin::domain::order::ledger::{EntryKind, amount_base, check_manual_refund, settle};
use crate::shop_admin::domain::order::status::{is_called_off, payment};

/// Where money comes from: a hand entry is checked against the accounting period and, for a refund, what was
/// received; money a gateway or carrier confirmed is always recorded.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// An administrator typed it.
    Manual,
    /// A payment gateway confirmed it.
    Gateway,
    /// A carrier settled cash on delivery.
    Cod,
}

/// One ledger line to write.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Payment or refund.
    pub kind: EntryKind,
    /// Positive amount, order currency.
    pub amount: Decimal,
    /// Method key (empty: by hand).
    pub method: Option<String>,
    /// Gateway reference — a line with a reference already written is skipped.
    pub reference: Option<String>,
    /// When the money moved (`YYYY-MM-DD` or `YYYY-MM-DD HH:MM[:SS]`); now when absent.
    pub paid_at: Option<String>,
    /// Note.
    pub note: Option<String>,
    /// Origin.
    pub source: Source,
    /// History line written with it (the default says the amount and date).
    pub history: Option<String>,
}

/// What [`record`] did.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    /// A new line; the money of the order after it.
    Added {
        /// Net received.
        received: Decimal,
    },
    /// A line with this reference exists: nothing written.
    AlreadyRecorded,
}

/// Writes `entry` for `order`, locked by the caller's transaction, then derives the money of the order again.
///
/// # Errors
///
/// Database failures; [`OrderRule::PeriodClosed`] or [`OrderRule::RefundOverReceived`] as the error (the caller's
/// transaction rolls back).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
pub async fn record(
    tx: &mut Transaction<'_>,
    order: &LockedOrder,
    entry: &Entry,
    admin: &str,
) -> laravel::Result<Recorded> {
    if entry.source == Source::Manual {
        let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| StoreId::root());
        let day: String = match entry.paid_at.as_deref() {
            Some(at) => at.chars().take(10).collect(),
            None => db::query!(tx, "SELECT to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD')")
                .scalar::<String>()
                .await?
                .unwrap_or_default(),
        };
        if !registered_order_hooks().await?.period_open(&store, &day).await {
            return Err(laravel::Error::from(OrderRule::PeriodClosed));
        }
        if entry.kind == EntryKind::Refund {
            check_manual_refund(&entry.amount, &order.received).map_err(laravel::Error::from)?;
        }
    }
    let id = laravel::str::uuid7().to_string();
    let (kind, amount) = (entry.kind.as_str(), &entry.amount);
    let base = amount_base(amount, &order.exchange_rate);
    let (currency, rate) = (&order.currency, &order.exchange_rate);
    let method = entry.method.as_deref().filter(|m| !m.trim().is_empty());
    let reference = entry.reference.as_deref().filter(|r| !r.trim().is_empty());
    let paid_at = entry.paid_at.as_deref();
    let note = entry.note.as_deref();
    let (order_id, customer) = (order.id.as_str(), order.customer_id.as_str());
    let admin = (admin != "0").then_some(admin);
    let inserted = db::query!(
        tx,
        "INSERT INTO gp247_shop_order_transaction (id, order_id, type, amount, amount_base, currency, exchange_rate, method,
             gateway_transaction_id, paid_at, admin_id, customer_id, note, created_at, updated_at)
         VALUES ({id}, {order_id}, {kind}, {amount}, {base}, {currency}, {rate}, {method}, {reference},
             COALESCE(CAST({paid_at}::text AS timestamp(0)), (now() AT TIME ZONE 'UTC')::timestamp(0)), {admin}, {customer},
             {note}, (now() AT TIME ZONE 'UTC')::timestamp(0), (now() AT TIME ZONE 'UTC')::timestamp(0))
         ON CONFLICT (gateway_transaction_id) DO NOTHING RETURNING to_char(paid_at, 'YYYY-MM-DD HH24:MI:SS')"
    )
    .scalar::<String>()
    .await?;
    let Some(shown_at) = inserted else {
        return Ok(Recorded::AlreadyRecorded);
    };
    let received = recalc(tx, order).await?;
    let content = entry.history.clone().unwrap_or_else(|| match entry.kind {
        EntryKind::Payment => payment_recorded(&amount.to_string(), &shown_at),
        EntryKind::Refund => refund_recorded(&amount.to_string(), &shown_at),
    });
    append_history(tx, order_id, &content, admin.unwrap_or("0"), order.status).await?;
    if entry.kind == EntryKind::Payment && entry.source != Source::Manual {
        tell_money_to_return(order, &received);
    }
    Ok(Recorded::Added { received })
}

/// Tells whoever may open `order` that money which just came in — making `received` in all — has to go back: the order was
/// called off, or cost less. Money an administrator typed is not told: they know.
fn tell_money_to_return(order: &LockedOrder, received: &Decimal) {
    if is_called_off(order.status) {
        tell(&order.id, "admin.notice.payment_on_ended_order");
    } else if settle(&order.total, received, &Decimal::from(0)).payment_status == payment::REFUND {
        tell_overpaid(&order.id);
    }
}

/// Tells whoever may open order `id` that somebody holds more of its money than it costs. For money the ledger does not take:
/// a carrier collected cash the order no longer owed.
///
/// AI-DLC: unit shop-admin · story US-shop-shipping-cod
pub fn tell_overpaid(id: &str) {
    tell(id, "admin.notice.payment_over_order");
}

/// Sends the notice `text` about order `id`.
fn tell(id: &str, text: &str) {
    notify(Notice {
        kind: ORDER_NOTICE.to_string(),
        id: id.to_string(),
        text: NoticeText::new(text).with("id", id),
        author: None,
    });
}

/// Derives `received`, `balance` and the payment status of `order` from its ledger (S-Cart PHP `recalcReceived`).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
pub async fn recalc(tx: &mut Transaction<'_>, order: &LockedOrder) -> laravel::Result<Decimal> {
    let order_id = order.id.as_str();
    let (payments, refunds, total) = db::query!(
        tx,
        "SELECT COALESCE(SUM(CASE WHEN t.type = 'payment' THEN t.amount ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN t.type = 'refund' THEN t.amount ELSE 0 END), 0),
                COALESCE(max(o.total), 0)
         FROM gp247_shop_order o LEFT JOIN gp247_shop_order_transaction t ON t.order_id = o.id AND t.deleted_at IS NULL
         WHERE o.id = {order_id}"
    )
    .select_as::<(Decimal, Decimal, Decimal)>()
    .await?
    .into_iter()
    .next()
    .unwrap_or_else(|| (Decimal::from(0), Decimal::from(0), Decimal::from(0)));
    let settled = settle(&total, &payments, &refunds);
    let (received, balance, status) = (&settled.received, &settled.balance, settled.payment_status);
    db::query!(
        tx,
        "UPDATE gp247_shop_order SET received = {received}, balance = {balance}, payment_status = {status},
                updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {order_id}"
    )
    .update()
    .await?;
    if payment::is_covered(status) {
        // WHY here: money may come from a gateway, a carrier or an administrator; the messages of an order waiting for it
        // leave whoever brought it in.
        placed::release(tx, order_id).await?;
    }
    if status != order.payment_status {
        OrderPaymentStatusChanged {
            id: order_id.to_string(),
            from: order.payment_status,
            to: status,
        }
        .dispatch()
        .await?;
    }
    Ok(settled.received)
}

/// Records money typed by an administrator on the order screen, in its own transaction.
///
/// # Errors
///
/// Outer: database failures, `404` for an order not in the store. Inner: [`OrderRule::PeriodClosed`],
/// [`OrderRule::RefundOverReceived`].
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
pub async fn record_by_hand(
    context: &WriteContext,
    order_id: &str,
    entry: Entry,
) -> laravel::Result<OrderOutcome<Recorded>> {
    let admin = admin_of(context);
    let store = context.store.clone();
    let result = db::transaction(async |tx| {
        let order = lock_order(tx, &store, order_id)
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        record(tx, &order, &entry, &admin).await
    })
    .await;
    match result {
        Ok(recorded) => Ok(Ok(recorded)),
        Err(error) => refusal(error),
    }
}
