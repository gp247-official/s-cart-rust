//! Payment purposes of orders for payment requests (ADR-shop-admin-order-payment-ledger-seam decision 4, S-Cart PHP
//! `Payment/Order{Balance,Refund}Purpose`): `order.balance` collects what is still owed, `order.refund` gives money back.
//! Their money reaches the order ledger inside the movement's transaction; a refund that brings the order to nothing
//! received moves it to Refunded through the status seam.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-payment-request-balance
// @aidlc-story US-SADM-order-payment-request-refund
// @aidlc-adr ADR-shop-admin-order-payment-ledger-seam

use gp247_core::admin_shell::application::translator::translator;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::compat_foundation::infrastructure::routes::normalize_prefix;
use gp247_core::kernel::StoreId;
use laravel::db;
use laravel::numeric::Decimal;

use super::hooks::registered_order_hooks;
use super::ledger::{Entry, Recorded, Source, record};
use super::queries::OrderMoney;
use super::record::{append_history, lock_order};
use super::status::change_locked;
use crate::payment::{
    Direction, MANUAL_GATEWAY, PaymentFuture, PaymentMovement, PaymentPurpose, PaymentRequest, RefundSource, Rejected,
    RequestToCheck, SubjectSpec, SubjectView,
};
use crate::payment_request::application::records::find_request;
use crate::payment_request::application::service::{PaymentContext, cancel};
use crate::shop_admin::domain::order::history::{PAID_AFTER_CANCEL, payment_request_settled};
use crate::shop_admin::domain::order::ledger::EntryKind;
use crate::shop_admin::domain::order::status::{
    CANCELED, NEW, PROCESSING, REFUNDED, is_called_off, is_locked, payment,
};

/// Subject type of an order.
pub const SUBJECT_ORDER: &str = "shop_order";
/// Key of the purpose collecting what an order still owes.
pub const ORDER_BALANCE: &str = "order.balance";
/// Key of the purpose collecting an order of the storefront when it is placed.
pub const ORDER_CHECKOUT: &str = "order.checkout";
/// Key of the purpose refunding an order.
pub const ORDER_REFUND: &str = "order.refund";

/// What a purpose reads of an order.
#[derive(Debug, Clone, db::FromRow)]
struct OrderMoneyRow {
    store_id: String,
    currency: String,
    total: Decimal,
    received: Decimal,
}

/// The order `id`, with its money.
async fn order_money(id: &str) -> laravel::Result<Option<OrderMoneyRow>> {
    Ok(db::query!(
        "SELECT COALESCE(store_id, '1') AS store_id, currency, COALESCE(total, 0) AS total, COALESCE(received, 0) AS received
         FROM gp247_shop_order WHERE id = {id}"
    )
    .select_as::<OrderMoneyRow>()
    .await?
    .into_iter()
    .next())
}

/// Most a request of `purpose` may ask for an order: what is owed (balance) or what was received (refund).
fn ceiling(purpose: &str, order: &OrderMoneyRow) -> Decimal {
    let zero = Decimal::from(0);
    let room = if purpose == ORDER_REFUND {
        order.received.clone()
    } else {
        order.total.clone() - &order.received
    };
    if room > zero { room } else { zero }
}

/// Checks a request against its order: an order of the same store and currency, an amount within the ceiling.
async fn validate(purpose: &str, request: &RequestToCheck) -> Result<(), Rejected> {
    let reject = |field: Option<&'static str>, key: &str| Rejected {
        field,
        message: key.to_string(),
    };
    if request.subject_type.as_deref() != Some(SUBJECT_ORDER) {
        return Err(reject(Some("subject_type"), "admin.order.payment_request_needs_order"));
    }
    let Some(id) = request.subject_id.as_deref().filter(|id| !id.trim().is_empty()) else {
        return Err(reject(Some("subject_id"), "admin.order.payment_request_needs_order"));
    };
    let order = match order_money(id.trim()).await {
        Ok(Some(order)) => order,
        Ok(None) => return Err(reject(Some("subject_id"), "admin.order.payment_request_order_missing")),
        Err(error) => {
            tracing::error!(%error, "an order payment request could not be checked");
            return Err(reject(Some("subject_id"), "admin.order.payment_request_order_missing"));
        }
    };
    if order.store_id != request.store_id {
        return Err(reject(Some("subject_id"), "admin.order.payment_request_other_store"));
    }
    if !order.currency.eq_ignore_ascii_case(&request.currency) {
        const KEY: &str = "admin.order.payment_request_other_currency";
        let message = match translator().await {
            Ok(labels) => labels.get(KEY, &[("currency", &order.currency)]),
            Err(_) => KEY.to_string(),
        };
        return Err(Rejected {
            field: Some("currency"),
            message,
        });
    }
    if request.amount > ceiling(purpose, &order) {
        return Err(Rejected {
            field: None,
            message: over_message(&order.currency, &ceiling(purpose, &order)).await,
        });
    }
    Ok(())
}

/// What is shown for a request above `max` of an order in `currency` (the key when the texts cannot be read).
pub async fn over_message(currency: &str, max: &Decimal) -> String {
    const KEY: &str = "admin.order.payment_request_over";
    let (Ok(labels), Ok(money)) = (translator().await, OrderMoney::load().await) else {
        return KEY.to_string();
    };
    let max = format!("{} {currency}", money.shown(currency, max, false));
    labels.get(KEY, &[("max", &max)])
}

/// The order a request is for, as the request screen shows it.
async fn describe(purpose: &str, request: &PaymentRequest) -> Option<SubjectView> {
    let id = request.subject_id.as_deref()?;
    let order = order_money(id).await.ok()??;
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    Some(SubjectView {
        label: format!("#{id}"),
        url: Some(format!("/{}/order/detail/{id}", prefix.trim_matches('/'))),
        suggested_amount: Some(ceiling(purpose, &order)),
    })
}

/// The subject field: an order id.
fn order_subject() -> SubjectSpec {
    SubjectSpec {
        types: vec![(
            SUBJECT_ORDER.to_string(),
            "admin.order.payment_request_subject_order".to_string(),
        )],
        label_key: "admin.order.payment_request_subject_order".to_string(),
        help_key: Some("admin.order.payment_request_subject_help".to_string()),
    }
}

/// Writes the money of `movement` to the ledger of the request's order, inside the movement's transaction.
async fn to_ledger(request: &PaymentRequest, movement: &PaymentMovement, kind: EntryKind) -> laravel::Result<()> {
    let Some(order_id) = request.subject_id.clone() else {
        return Ok(());
    };
    let store = StoreId::parse(&request.store_id).unwrap_or_else(|_| StoreId::root());
    let manual = movement.gateway == MANUAL_GATEWAY;
    let entry = Entry {
        kind,
        amount: movement.amount.clone(),
        method: (!manual).then(|| movement.gateway.clone()),
        reference: Some(
            movement
                .gateway_ref
                .clone()
                .filter(|r| !r.trim().is_empty())
                .unwrap_or_else(|| format!("payreq-mv-{}", movement.id)),
        ),
        // WHY both the date and the administrator: a hand entry dated in a closed period is refused here as on the
        // order screen, and the history names who recorded it.
        paid_at: movement.paid_at.map(|at| at.strftime("%Y-%m-%d %H:%M:%S").to_string()),
        note: Some(format!("Payment request #{}", request.id)),
        source: if manual { Source::Manual } else { Source::Gateway },
        history: Some(payment_request_settled(request.id)),
    };
    let refund = request.purpose == ORDER_REFUND;
    let admin = movement.admin_id.clone().unwrap_or_else(|| "0".to_string());
    let hooks = registered_order_hooks().await?.status_keys();
    // WHY a nested transaction: the movement's transaction is open; this one becomes a savepoint inside it, so an
    // error here rolls the movement back too.
    db::transaction(async |tx| {
        let Some(order) = lock_order(tx, &store, &order_id).await? else {
            // WHY an error: confirmed money with no order to hold it must not vanish; the movement rolls back and the
            // gateway / administrator sees the failure.
            tracing::error!(order = %order_id, request = request.id, "payment request money for an order that no longer exists");
            return Err(laravel::Error::msg("the order of this payment request no longer exists"));
        };
        let recorded = record(tx, &order, &entry, &admin).await?;
        if request.purpose == ORDER_CHECKOUT && kind == EntryKind::Payment && matches!(recorded, Recorded::Added { .. }) {
            checkout_paid(tx, &store, &order_id, &admin, hooks.clone()).await?;
        }
        if request.purpose == ORDER_BALANCE
            && kind == EntryKind::Payment
            && order.status == CANCELED
            && matches!(recorded, Recorded::Added { .. })
        {
            append_history(tx, &order_id, PAID_AFTER_CANCEL, &admin, order.status).await?;
        }
        if refund
            && kind == EntryKind::Refund
            && let Recorded::Added { received } = recorded
            && received <= Decimal::from(0)
            && order.status != CANCELED
            && order.status != REFUNDED
        {
            let order = lock_order(tx, &store, &order_id).await?.ok_or_else(|| laravel::abort(404))?;
            change_locked(tx, &order, REFUNDED, None, &admin, hooks.clone()).await?;
        }
        Ok(())
    })
    .await
}

/// What the money of a checkout does to its order: one paid in full, or more, and still New is taken in hand. Money for an order
/// cancelled meanwhile stays in the ledger and is said in the history — giving the order its stock back, or the customer
/// their money, is the shopkeeper's decision.
async fn checkout_paid(
    tx: &mut db::Transaction<'_>,
    store: &StoreId,
    order_id: &str,
    admin: &str,
    hooks: Vec<String>,
) -> laravel::Result<()> {
    let order = lock_order(tx, store, order_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if order.status == CANCELED {
        append_history(tx, order_id, PAID_AFTER_CANCEL, admin, order.status).await?;
    } else if order.status == NEW && payment::is_covered(order.payment_status) {
        change_locked(tx, &order, PROCESSING, None, admin, hooks).await?;
    }
    Ok(())
}

/// `order.balance`: collects what an order still owes.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-request-balance
pub struct OrderBalancePurpose;

impl PaymentPurpose for OrderBalancePurpose {
    fn key(&self) -> &str {
        ORDER_BALANCE
    }

    fn label_key(&self) -> &str {
        "admin.order.payment_request_purpose_balance"
    }

    fn directions(&self) -> &[Direction] {
        &[Direction::In]
    }

    fn subject(&self) -> Option<SubjectSpec> {
        Some(order_subject())
    }

    fn still_payable<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, bool> {
        Box::pin(payable(request))
    }

    fn refund_room<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, laravel::Result<Option<Decimal>>> {
        Box::pin(still_held(request))
    }

    fn validate_request<'a>(&'a self, request: &'a RequestToCheck) -> PaymentFuture<'a, Result<(), Rejected>> {
        Box::pin(validate(ORDER_BALANCE, request))
    }

    fn describe_subject<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, Option<SubjectView>> {
        Box::pin(describe(ORDER_BALANCE, request))
    }

    fn on_settled<'a>(
        &'a self,
        request: &'a PaymentRequest,
        movement: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>> {
        Box::pin(to_ledger(request, movement, EntryKind::Payment))
    }

    fn on_reversed<'a>(
        &'a self,
        request: &'a PaymentRequest,
        movement: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>> {
        Box::pin(to_ledger(request, movement, EntryKind::Refund))
    }
}

/// `order.checkout`: collects an order of the storefront through the gateway its customer chose
/// (ADR-storefront-checkout-payment-methods decisions 3 and 9). Written with the order, so an order waiting for a gateway
/// is always recognized by it, whatever becomes of the gateway.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub struct OrderCheckoutPurpose;

impl PaymentPurpose for OrderCheckoutPurpose {
    fn key(&self) -> &str {
        ORDER_CHECKOUT
    }

    fn label_key(&self) -> &str {
        "admin.order.payment_request_purpose_checkout"
    }

    fn directions(&self) -> &[Direction] {
        &[Direction::In]
    }

    fn subject(&self) -> Option<SubjectSpec> {
        Some(order_subject())
    }

    fn offered_by_hand(&self) -> bool {
        false
    }

    fn still_payable<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, bool> {
        Box::pin(payable(request))
    }

    fn refund_room<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, laravel::Result<Option<Decimal>>> {
        Box::pin(still_held(request))
    }

    fn validate_request<'a>(&'a self, request: &'a RequestToCheck) -> PaymentFuture<'a, Result<(), Rejected>> {
        Box::pin(validate(ORDER_CHECKOUT, request))
    }

    fn describe_subject<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, Option<SubjectView>> {
        Box::pin(describe(ORDER_CHECKOUT, request))
    }

    fn on_settled<'a>(
        &'a self,
        request: &'a PaymentRequest,
        movement: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>> {
        Box::pin(to_ledger(request, movement, EntryKind::Payment))
    }

    fn on_reversed<'a>(
        &'a self,
        request: &'a PaymentRequest,
        movement: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>> {
        Box::pin(to_ledger(request, movement, EntryKind::Refund))
    }
}

/// What the order of `request` still holds of its customer's money: more than that cannot go back.
async fn still_held(request: &PaymentRequest) -> laravel::Result<Option<Decimal>> {
    let Some(id) = request.subject_id.as_deref() else {
        return Ok(None);
    };
    Ok(order_money(id).await?.map(|order| order.received.max(Decimal::from(0))))
}

/// [`still_owed`] as the payment page asks it: an order that cannot be read takes no money.
async fn payable(request: &PaymentRequest) -> bool {
    match still_owed(request).await {
        Ok(owed) => owed.is_some_and(|owed| request.outstanding() <= owed),
        Err(error) => {
            tracing::error!(%error, request = request.id, "an order could not be read before a payment");
            false
        }
    }
}

/// What the order of `request` still owes; `None` when it wants no money any more: canceled, failed, refunded, paid in full, or
/// gone. An order that is done may still owe — goods first, money later — and its balance is asked for with a link of the shop;
/// only the payment of the checkout ends there.
async fn still_owed(request: &PaymentRequest) -> laravel::Result<Option<Decimal>> {
    let Some(id) = request.subject_id.as_deref() else {
        return Ok(None);
    };
    let row: Option<(i32, Decimal)> =
        db::query!("SELECT status, COALESCE(total, 0) - COALESCE(received, 0) FROM gp247_shop_order WHERE id = {id}")
            .select_as()
            .await?
            .into_iter()
            .next();
    Ok(row
        .filter(|(status, owed)| {
            let ended = is_called_off(*status) || (request.purpose == ORDER_CHECKOUT && is_locked(*status));
            !ended && *owed > Decimal::from(0)
        })
        .map(|(_, owed)| owed))
}

/// Closes the open requests of order `order_id` that no longer want their money: the order was finalized or paid another
/// way. A link of the shop for more than is still owed takes no money, but stays for the shop to correct. Runs on its own after the order's transaction — nothing that holds an order may wait for a request,
/// the order in which a gateway's confirmation locks them — and what it misses is refused by the purposes anyway.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub async fn close_stale_checkouts(order_id: &str) -> laravel::Result<()> {
    close_checkouts(order_id, true).await
}

/// Closes the open checkout requests of order `order_id`, whatever it owes: it is to be paid another way than through a
/// gateway. As [`close_stale_checkouts`], on its own after the order's transaction.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub async fn close_all_checkouts(order_id: &str) -> laravel::Result<()> {
    close_checkouts(order_id, false).await
}

/// Closes the open requests collecting the money of order `order_id`: those that no longer want it when `only_stale`, else
/// every one made by the checkout.
async fn close_checkouts(order_id: &str, only_stale: bool) -> laravel::Result<()> {
    let purposes: &[&str] = if only_stale {
        &[ORDER_CHECKOUT, ORDER_BALANCE]
    } else {
        &[ORDER_CHECKOUT]
    };
    let ids: Vec<(i64,)> = db::query!(
        "SELECT id FROM gp247_payment_request
         WHERE purpose IN ({...purposes}) AND subject_type = {SUBJECT_ORDER} AND subject_id = {order_id} AND status = 'open'"
    )
    .select_as()
    .await?;
    for (id,) in ids {
        let Some(row) = find_request(id, None).await? else {
            continue;
        };
        let request = row.to_domain();
        let wanted = match still_owed(&request).await? {
            Some(owed) => request.purpose == ORDER_BALANCE || request.outstanding() <= owed,
            None => false,
        };
        if !only_stale || !wanted {
            // WHY ignored: the only refusal is money recorded meanwhile, which then keeps the request as it is.
            let _ = cancel(&row, None).await?;
        }
    }
    Ok(())
}

/// `order.refund`: gives money of an order back, through the gateway that collected it or by hand.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-request-refund
pub struct OrderRefundPurpose;

impl PaymentPurpose for OrderRefundPurpose {
    fn key(&self) -> &str {
        ORDER_REFUND
    }

    fn label_key(&self) -> &str {
        "admin.order.payment_request_purpose_refund"
    }

    fn directions(&self) -> &[Direction] {
        &[Direction::Out]
    }

    fn subject(&self) -> Option<SubjectSpec> {
        Some(order_subject())
    }

    fn validate_request<'a>(&'a self, request: &'a RequestToCheck) -> PaymentFuture<'a, Result<(), Rejected>> {
        Box::pin(validate(ORDER_REFUND, request))
    }

    fn describe_subject<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, Option<SubjectView>> {
        Box::pin(describe(ORDER_REFUND, request))
    }

    fn refund_sources<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, Vec<RefundSource>> {
        Box::pin(async move {
            match sources(request).await {
                Ok(found) => found,
                Err(error) => {
                    tracing::error!(%error, "refund sources of an order could not be read");
                    Vec::new()
                }
            }
        })
    }

    fn on_settled<'a>(
        &'a self,
        request: &'a PaymentRequest,
        movement: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>> {
        Box::pin(to_ledger(request, movement, EntryKind::Refund))
    }

    fn on_reversed<'a>(
        &'a self,
        _request: &'a PaymentRequest,
        _movement: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

/// Payments of the order a gateway can give back: lines paid through a running gateway that refunds, with its
/// reference, each at most what is still received.
async fn sources(request: &PaymentRequest) -> laravel::Result<Vec<RefundSource>> {
    let Some(order_id) = request.subject_id.as_deref() else {
        return Ok(Vec::new());
    };
    let Some(order) = order_money(order_id).await? else {
        return Ok(Vec::new());
    };
    let lines: Vec<(String, String, Decimal)> = db::query!(
        "SELECT method, gateway_transaction_id, amount FROM gp247_shop_order_transaction
         WHERE order_id = {order_id} AND type = 'payment' AND deleted_at IS NULL
           AND method IS NOT NULL AND method <> '' AND method <> {MANUAL_GATEWAY} AND gateway_transaction_id IS NOT NULL
         ORDER BY paid_at, created_at"
    )
    .select_as()
    .await?;
    if lines.is_empty() {
        return Ok(Vec::new());
    }
    let context = PaymentContext::load().await?;
    let store = StoreId::parse(&request.store_id).unwrap_or_else(|_| StoreId::root());
    Ok(lines
        .into_iter()
        .filter(|(method, _, _)| {
            context
                .gateways
                .find(method, &store, &context.snapshot)
                .is_some_and(|entry| entry.refunds && entry.gateway.refunder().is_some())
        })
        .map(|(method, reference, amount)| RefundSource {
            label: format!("{method} {reference}"),
            refundable: if amount < order.received {
                amount
            } else {
                order.received.clone()
            },
            gateway: method,
            gateway_ref: reference,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(total: &str, received: &str) -> OrderMoneyRow {
        OrderMoneyRow {
            store_id: "1".into(),
            currency: "USD".into(),
            total: total.parse().unwrap(),
            received: received.parse().unwrap(),
        }
    }

    #[test]
    fn a_balance_asks_at_most_what_is_owed_and_a_refund_what_was_received() {
        assert_eq!(
            ceiling(ORDER_BALANCE, &row("100", "30")),
            "70".parse::<Decimal>().unwrap()
        );
        assert_eq!(
            ceiling(ORDER_REFUND, &row("100", "30")),
            "30".parse::<Decimal>().unwrap()
        );
        assert_eq!(ceiling(ORDER_BALANCE, &row("100", "120")), Decimal::from(0));
        assert_eq!(ceiling(ORDER_REFUND, &row("100", "0")), Decimal::from(0));
    }
}
