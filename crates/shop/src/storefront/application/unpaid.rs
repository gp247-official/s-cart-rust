//! Orders whose shopper chose to pay online and never did (ADR-storefront-checkout-payment-methods): after the time the
//! store allows, the order is canceled and its goods go back to stock. Only an order still waiting for its first money is
//! touched — never cash on delivery, a transfer, an order an administrator took up, or one whose shopper was sent to a
//! gateway within the last hour.
// @aidlc-unit storefront
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-adr ADR-storefront-checkout-payment-methods

use std::collections::BTreeMap;

use gp247_core::kernel::StoreId;
use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;
use laravel::time::ToSpan;

use crate::compat_foundation::application::settings::effective;
use crate::payment_request::application::gateway_flow::collect_started_at;
use crate::payment_request::application::records::{RequestRow, lock_request, now};
use crate::payment_request::application::service::cancel;
use crate::shop_admin::application::order::hooks::registered_order_hooks;
use crate::shop_admin::application::order::place::open_request;
use crate::shop_admin::application::order::placed::KIND_PLACED;
use crate::shop_admin::application::order::purposes::{ORDER_CHECKOUT, SUBJECT_ORDER};
use crate::shop_admin::application::order::record::lock_order;
use crate::shop_admin::application::order::status::change_locked;
use crate::shop_admin::domain::order::status::{CANCELED, NEW};
use crate::shop_admin::domain::shop_settings::{UNPAID_CANCEL, UNPAID_CANCEL_RANGE};

/// Hours a shopper sent to a gateway keeps the order.
const AT_GATEWAY_HOURS: i32 = 1;
/// Minutes past the time allowed after which going to the gateway no longer keeps it.
const GRACE_MINUTES: i64 = 360;
/// Orders looked at in one query; the run goes on until it has seen them all.
const BATCH: i64 = 500;
/// Times one cancellation is tried when it meets a deadlock.
const ATTEMPTS: u32 = 3;

/// What one run did.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnpaidRun {
    /// Orders canceled.
    pub canceled: usize,
    /// Orders that could not be canceled; the next run tries them again.
    pub failed: usize,
}

/// One order that may be overdue.
#[derive(db::FromRow)]
struct Candidate {
    request_id: i64,
    order_id: String,
    store_id: String,
    age_minutes: i64,
}

/// Minutes `values` gives an unpaid order; `None` when it is never canceled. A value nobody can read counts as the
/// default, not as "never" nor as "at once".
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub fn minutes_allowed(values: &BTreeMap<String, String>) -> Option<i64> {
    let (key, _, default) = UNPAID_CANCEL;
    let (min, max) = UNPAID_CANCEL_RANGE;
    let read = |text: &str| {
        text.trim()
            .parse::<i64>()
            .ok()
            .filter(|minutes| (min..=max).contains(minutes))
    };
    values
        .get(key)
        .and_then(|value| read(value))
        .or_else(|| read(default))
        .filter(|minutes| *minutes > 0)
}

/// Whether the payer of `request`, asked for `age` minutes of the `allowed` ones, was sent to a gateway so recently that
/// they may still be paying there. Going back to the gateway again and again does not hold the goods for ever.
fn at_gateway(request: &RequestRow, age: i64, allowed: i64) -> bool {
    age < allowed.saturating_add(GRACE_MINUTES)
        && collect_started_at(request.metadata.as_deref())
            .is_some_and(|sent| sent > laravel::now().timestamp() - AT_GATEWAY_HOURS.hours())
}

/// Cancels every overdue order, each in its own transaction.
///
/// # Errors
///
/// Failures reading the orders or the settings; a single order that cannot be canceled is reported and counted.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub async fn cancel_overdue() -> laravel::Result<UnpaidRun> {
    let hooks = registered_order_hooks().await?.status_keys();
    let mut allowed: BTreeMap<String, Option<i64>> = BTreeMap::new();
    let mut run = UnpaidRun::default();
    let mut after = 0_i64;
    loop {
        // WHY the age of the request, not of the order: asking again for an order reopened by the shop, or whose amount
        // changed, gives its shopper the whole time again.
        let page = db::query!(
            "SELECT r.id AS request_id, o.id AS order_id, COALESCE(o.store_id, '1') AS store_id,
                    floor(extract(epoch FROM (now() AT TIME ZONE 'UTC') - r.created_at) / 60)::bigint AS age_minutes
             FROM gp247_payment_request r JOIN gp247_shop_order o ON o.id = r.subject_id
             WHERE r.id > {after} AND r.purpose = {ORDER_CHECKOUT} AND r.subject_type = {SUBJECT_ORDER}
               AND r.status = 'open' AND o.channel IN ('web', 'api') AND o.status = {NEW} AND COALESCE(o.received, 0) = 0
               AND EXISTS (SELECT 1 FROM gp247_shop_order_effect e
                           WHERE e.order_id = o.id AND e.kind = {KIND_PLACED} AND e.status = 'waiting')
             ORDER BY r.id LIMIT {BATCH}"
        )
        .select_as::<Candidate>()
        .await?;
        let Some(last) = page.last() else {
            return Ok(run);
        };
        after = last.request_id;
        for candidate in page {
            let store = StoreId::parse(&candidate.store_id).unwrap_or_else(|_| StoreId::root());
            let minutes = match allowed.get(&candidate.store_id) {
                Some(known) => *known,
                None => {
                    let read = minutes_allowed(&effective(&store).await?);
                    allowed.insert(candidate.store_id.clone(), read);
                    read
                }
            };
            let Some(minutes) = minutes.filter(|minutes| candidate.age_minutes >= *minutes) else {
                continue;
            };
            match cancel_one(&candidate, &store, minutes, &hooks).await {
                Ok(true) => run.canceled += 1,
                Ok(false) => {}
                // WHY go on: one order that cannot be canceled must not keep the goods of the others.
                Err(error) => {
                    tracing::error!(order = %candidate.order_id, "an unpaid order could not be canceled");
                    laravel::report(error);
                    run.failed += 1;
                }
            }
        }
    }
}

/// Whether order `order_id`, locked, still waits for the money of `request` alone: the shop did not take it in hand by
/// agreeing on another way to pay, nor by asking for its money with a payment link of its own.
async fn still_waits(tx: &mut Transaction<'_>, request: &RequestRow, order_id: &str) -> laravel::Result<bool> {
    let (id, at) = (request.id, now());
    Ok(db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM gp247_shop_order_effect
                        WHERE order_id = {order_id} AND kind = {KIND_PLACED} AND status = 'waiting')
            AND NOT EXISTS (SELECT 1 FROM gp247_payment_request
                            WHERE subject_type = {SUBJECT_ORDER} AND subject_id = {order_id} AND id <> {id}
                              AND direction = 'in' AND status IN ('open', 'partially_settled')
                              AND (expires_at IS NULL OR expires_at > {at}))"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or_default())
}

/// Cancels one order when, under both locks, it still waits for its first money.
async fn cancel_one(candidate: &Candidate, store: &StoreId, minutes: i64, hooks: &[String]) -> laravel::Result<bool> {
    let note = format!("Canceled: not paid online within {minutes} minutes");
    let note = note.as_str();
    db::transaction_with_attempts(ATTEMPTS, async |tx| {
        // WHY the request first: every path of the shop locks request, order, products in this order.
        let Some(request) = lock_request(candidate.request_id).await? else {
            return Ok(false);
        };
        if request.status != "open"
            || request.settled_amount > Decimal::from(0)
            || at_gateway(&request, candidate.age_minutes, minutes)
        {
            return Ok(false);
        }
        let Some(order) = lock_order(tx, store, &candidate.order_id).await? else {
            return Ok(false);
        };
        if order.status != NEW || order.received != Decimal::from(0) || !still_waits(tx, &request, &order.id).await? {
            return Ok(false);
        }
        if cancel(&request, None).await?.is_err() {
            return Ok(false);
        }
        change_locked(tx, &order, CANCELED, Some(note), "0", hooks.to_vec()).await?;
        Ok(true)
    })
    .await
}

/// Calls off order `id` of `store` for the shopper who made it in an application: nothing was paid and the shop has not taken it
/// up. `true` also when it was called off before; `false` when it may not be. Money a gateway confirms afterwards is still
/// recorded, for the shop to give back.
///
/// # Errors
///
/// Database or queue failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cancel-unpaid-order
pub async fn cancel_by_shopper(store: &StoreId, id: &str) -> laravel::Result<bool> {
    let hooks = registered_order_hooks().await?.status_keys();
    db::transaction_with_attempts(ATTEMPTS, async |tx| {
        // WHY the request first: as in `cancel_one`.
        let request = match open_request(id).await? {
            Some(request) => lock_request(request).await?,
            None => None,
        };
        let Some(order) = lock_order(tx, store, id).await? else {
            return Ok(false);
        };
        if order.status == CANCELED {
            return Ok(true);
        }
        let by_application = db::query!(
            tx,
            "SELECT EXISTS(SELECT 1 FROM gp247_shop_order WHERE id = {id} AND channel = 'api')"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or_default();
        if !by_application || order.status != NEW || order.received != Decimal::from(0) {
            return Ok(false);
        }
        if let Some(request) = &request
            && cancel(request, None).await?.is_err()
        {
            return Ok(false);
        }
        let note = Some("Canceled by the customer in the application");
        change_locked(tx, &order, CANCELED, note, "0", hooks.clone()).await?;
        Ok(true)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(value: &str) -> BTreeMap<String, String> {
        [(UNPAID_CANCEL.0.to_string(), value.to_string())].into()
    }

    #[test]
    fn zero_never_cancels_and_an_unreadable_value_is_the_default() {
        assert_eq!(minutes_allowed(&set("0")), None);
        assert_eq!(minutes_allowed(&set(" 30 ")), Some(30));
        assert_eq!(minutes_allowed(&set("soon")), Some(1440));
        assert_eq!(minutes_allowed(&set("-5")), Some(1440));
        assert_eq!(minutes_allowed(&BTreeMap::new()), Some(1440));
    }
}
