//! What happens once an order of the storefront is placed (ADR-storefront-customer-mail decisions 1 and 2): the messages to
//! the customer and the shop, then every plugin hook, each a recorded step of a durable workflow retried on its own — one
//! that fails for good does not hold back the others. Exactly one row of `gp247_shop_order_effect` per order
//! (`kind = 'placed'`) says where this stands; it is written in the order's own transaction, so a server stopping right
//! after the order is saved loses nothing: the scheduler starts what never started. An order paid through a gateway waits
//! there until its money is in.
// @aidlc-unit storefront
// @aidlc-story US-SADM-003
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-story US-LW-commerce-tracking-events
// @aidlc-adr ADR-storefront-customer-mail
// @aidlc-adr ADR-storefront-checkout-payment-methods

use gp247_core::kernel::{Locale, StoreId};
use laravel::db::{self, Transaction};
use laravel::queue::Queueable;
use laravel::time::ToSpan;
use laravel::workflow::{Run, StepFailed, workflow};
use serde::{Deserialize, Serialize};

use super::effects::{HOOK_TRIES, is_replaced};
use super::hooks::{PlacedOrder, registered_order_hooks};
use super::record::append_history;
use crate::shop_admin::domain::order::history::side_effects_failed;
use crate::shop_admin::domain::order::status::NEW;
use crate::storefront::application::order_mail::{self, Audience};

/// Kind of the effect row of a placed order.
pub const KIND_PLACED: &str = "placed";
/// Step sending the message to the customer.
pub const MAIL_CUSTOMER: &str = "mail customer";
/// Step sending the message to the shop.
pub const MAIL_STORE: &str = "mail store";
/// Prefix of a step calling a plugin hook.
const HOOK: &str = "hook ";
/// Longest error text kept on the row.
const ERROR_MAX: usize = 500;
/// Minutes a started order may wait for its worker before the scheduler looks at it.
const RESUME_AFTER_MINUTES: i32 = 2;

/// When the messages of an order leave.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Departure {
    /// As soon as it is placed (cash on delivery, transfer, nothing to pay).
    Now,
    /// When its money is in (paid through a gateway).
    WhenPaid,
}

/// What the row remembers of the moment the order was placed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Payload {
    #[serde(default)]
    locale: String,
}

/// The workflow of one placed order.
///
/// AI-DLC: unit storefront · story US-SADM-003
#[derive(Debug, Clone, Queueable)]
pub struct PlacedEffects {
    /// Row of `gp247_shop_order_effect`.
    pub effect_id: i64,
    /// The order.
    pub order: PlacedOrder,
    /// Steps to run, in order.
    pub steps: Vec<String>,
    /// Attempt of the row this run is; `0` in a run saved before runs were numbered.
    #[serde(default)]
    pub attempt: i32,
}

#[workflow(name = "shop.order.placed_effects")]
impl PlacedEffects {
    async fn handle(self, run: &Run) -> laravel::Result<()> {
        let run_id = run.id().to_string();
        run.step("record run", record_run(self.effect_id, self.attempt, run_id))
            .await?;
        let mut failed: Vec<(String, String)> = Vec::new();
        for step in &self.steps {
            let outcome = run
                .step(
                    step.clone(),
                    take_step(self.effect_id, self.attempt, step.clone(), self.order.clone()),
                )
                .tries(HOOK_TRIES)
                .backoff([10.seconds(), 1.minutes(), 10.minutes()])
                .await;
            if let Err(error) = outcome {
                match error.downcast_ref::<StepFailed>() {
                    Some(lost) => failed.push((step.clone(), lost.error().to_string())),
                    None => return Err(error),
                }
            }
        }
        run.step(
            "record outcome",
            record_outcome(self.effect_id, self.attempt, self.order.id.clone(), failed),
        )
        .await?;
        Ok(())
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        let lost = self
            .steps
            .iter()
            .map(|step| (step.clone(), error.to_string()))
            .collect();
        record_outcome(self.effect_id, self.attempt, self.order.id.clone(), lost).await
    }
}

/// Runs one step; every step of a run that was replaced is skipped, because the later one takes it.
async fn take_step(effect_id: i64, attempt: i32, step: String, order: PlacedOrder) -> laravel::Result<()> {
    if is_replaced(effect_id, attempt).await? {
        tracing::info!(%step, order = %order.id, attempt, "the side effects were run again; skipped");
        return Ok(());
    }
    match step.as_str() {
        MAIL_CUSTOMER => order_mail::send(&order, Audience::Customer).await,
        MAIL_STORE => order_mail::send(&order, Audience::Store).await,
        other => {
            let key = other.strip_prefix(HOOK).unwrap_or(other);
            let Some(hook) = registered_order_hooks().await?.status_hook_named(key) else {
                tracing::warn!(hook = %key, order = %order.id, "an order hook is no longer registered; skipped");
                return Ok(());
            };
            hook.on_placed(&order).await
        }
    }
}

/// Keeps the run id on the row, unless a later attempt has it.
async fn record_run(effect_id: i64, attempt: i32, run_id: String) -> laravel::Result<()> {
    db::query!(
        "UPDATE gp247_shop_order_effect SET run_id = {run_id}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {effect_id} AND ({attempt} = 0 OR attempt = {attempt})"
    )
    .update()
    .await?;
    Ok(())
}

/// Marks the row done, or failed with the steps lost and one history line for the shopkeeper, unless a later attempt has
/// the row.
async fn record_outcome(
    effect_id: i64,
    attempt: i32,
    order_id: String,
    lost: Vec<(String, String)>,
) -> laravel::Result<()> {
    let steps: Vec<String> = lost.iter().map(|(step, _)| step.clone()).collect();
    let status = if lost.is_empty() { "done" } else { "failed" };
    let failed = serde_json::to_string(&steps)?;
    let error: Option<String> = (!lost.is_empty()).then(|| {
        let text: Vec<String> = lost.iter().map(|(step, error)| format!("{step}: {error}")).collect();
        text.join("; ")
            .chars()
            .filter(|c| !c.is_control())
            .take(ERROR_MAX)
            .collect()
    });
    db::transaction(async |tx| {
        let recorded = db::query!(
            tx,
            "UPDATE gp247_shop_order_effect SET status = {status}, failed_hooks = {failed}, error = {error},
                    updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
             WHERE id = {effect_id} AND ({attempt} = 0 OR attempt = {attempt})"
        )
        .update()
        .await?;
        if recorded > 0 && !steps.is_empty() {
            let order_status = db::query!(tx, "SELECT status FROM gp247_shop_order WHERE id = {order_id}")
                .scalar::<i32>()
                .await?
                .unwrap_or(NEW);
            append_history(tx, &order_id, &side_effects_failed(&steps), "0", order_status).await?;
        }
        Ok(())
    })
    .await
}

/// Records the row of order `order_id`, just written by the caller's transaction, and starts its workflow when that
/// transaction commits, unless the order waits for its money.
///
/// # Errors
///
/// Database or queue failures.
///
/// AI-DLC: unit storefront · story US-SADM-003
pub async fn record(
    tx: &mut Transaction<'_>,
    order_id: &str,
    store: &StoreId,
    locale: &Locale,
    departure: Departure,
) -> laravel::Result<()> {
    let mut steps = vec![MAIL_CUSTOMER.to_string(), MAIL_STORE.to_string()];
    steps.extend(
        registered_order_hooks()
            .await?
            .status_keys()
            .iter()
            .map(|key| format!("{HOOK}{key}")),
    );
    let hooks = serde_json::to_string(&steps)?;
    let payload = serde_json::to_string(&Payload {
        locale: locale.as_str().to_string(),
    })?;
    let status = match departure {
        Departure::Now => "pending",
        Departure::WhenPaid => "waiting",
    };
    let store_id = store.as_str();
    let effect_id = db::query!(
        tx,
        "INSERT INTO gp247_shop_order_effect (order_id, store_id, kind, new_status, status, hooks, failed_hooks, attempt,
             payload, created_at, updated_at)
         VALUES ({order_id}, {store_id}, {KIND_PLACED}, {NEW}, {status}, {hooks}, '[]', 1, {payload},
             (now() AT TIME ZONE 'UTC')::timestamp(0), (now() AT TIME ZONE 'UTC')::timestamp(0))
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::Error::msg("the row of the placed order was not created"))?;
    if departure == Departure::Now {
        let order = PlacedOrder {
            id: order_id.to_string(),
            store_id: store_id.to_string(),
            locale: locale.as_str().to_string(),
        };
        start(effect_id, order, steps, 1).await?;
    }
    Ok(())
}

/// Starts the workflow of a row once; starting the same attempt again finds the run already there.
async fn start(effect_id: i64, order: PlacedOrder, steps: Vec<String>, attempt: i32) -> laravel::Result<()> {
    let key = format!("shop.order.{}.placed.{attempt}", order.id);
    PlacedEffects {
        effect_id,
        order,
        steps,
        attempt,
    }
    .start()
    .unique(key)
    .await?;
    Ok(())
}

/// A row to start.
#[derive(Debug, Clone, db::FromRow)]
struct Row {
    id: i64,
    order_id: String,
    store_id: String,
    hooks: String,
    attempt: i32,
    payload: Option<String>,
}

impl Row {
    /// Starts the steps `steps` of the row.
    async fn start(self, steps: Vec<String>) -> laravel::Result<()> {
        let payload: Payload = self
            .payload
            .as_deref()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        let order = PlacedOrder {
            id: self.order_id,
            store_id: self.store_id,
            locale: payload.locale,
        };
        start(self.id, order, steps, self.attempt).await
    }

    /// The steps of the row.
    fn steps(&self) -> Vec<String> {
        serde_json::from_str(&self.hooks).unwrap_or_default()
    }
}

/// Lets the messages of order `order_id` leave, when they waited for its money. Called by the ledger, inside its
/// transaction, whenever an order becomes fully paid — by a gateway or by hand, whatever its status.
///
/// # Errors
///
/// Database or queue failures.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub async fn release(tx: &mut Transaction<'_>, order_id: &str) -> laravel::Result<()> {
    let released = db::query!(
        tx,
        "UPDATE gp247_shop_order_effect SET status = 'pending', updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE order_id = {order_id} AND kind = {KIND_PLACED} AND status = 'waiting'
         RETURNING id, order_id, store_id, hooks, attempt, payload"
    )
    .select_as::<Row>()
    .await?;
    for row in released {
        let steps = row.steps();
        row.start(steps).await?;
    }
    Ok(())
}

/// Starts the orders whose workflow never started: the server stopped between saving the order and handing it to the
/// queue. An order whose workflow runs, or waits to try again, has a run id and is left alone. Returns how many had not
/// begun; one whose run is only waiting for its worker is among them and nothing is started for it.
///
/// # Errors
///
/// Database or queue failures.
///
/// AI-DLC: unit storefront · story US-SADM-003
pub async fn resume() -> laravel::Result<usize> {
    let rows = db::query!(
        "SELECT id, order_id FROM gp247_shop_order_effect
         WHERE kind = {KIND_PLACED} AND status = 'pending' AND run_id IS NULL
           AND updated_at < (now() AT TIME ZONE 'UTC') - make_interval(mins => {RESUME_AFTER_MINUTES})
         ORDER BY id LIMIT 200"
    )
    .select_as::<(i64, String)>()
    .await?;
    let mut started = 0;
    for (id, order) in rows {
        let begun = db::transaction(async |tx| {
            // WHY read again under a lock: its run may have begun, and even ended, since the list was read; a run that
            // ended would not stop a second one.
            let lost = db::query!(
                tx,
                "SELECT id FROM gp247_shop_order_effect
                 WHERE id = {id} AND status = 'pending' AND run_id IS NULL FOR UPDATE SKIP LOCKED"
            )
            .scalar::<i64>()
            .await?;
            if lost.is_some() {
                start_again(tx, id).await?;
            }
            Ok(lost.is_some())
        })
        .await;
        match begun {
            Ok(begun) => started += usize::from(begun),
            // WHY: one broken row must not keep the others from leaving; it is tried again at the next turn.
            Err(error) => {
                tracing::error!(%order, "the effects of a placed order could not be started");
                laravel::report(error);
            }
        }
    }
    Ok(started)
}

/// Starts a row of `kind = 'placed'` whose run never began, inside the caller's transaction, which locked it. It is the
/// same attempt: a run that was only waiting for its worker is found, not doubled.
///
/// WHY the row stays as it is: when the queue lost that run, nothing was started here, and only the age of the row tells
/// the shopkeeper that the messages are late.
async fn start_again(tx: &mut Transaction<'_>, effect_id: i64) -> laravel::Result<()> {
    let row = db::query!(
        tx,
        "SELECT id, order_id, store_id, hooks, attempt, payload FROM gp247_shop_order_effect WHERE id = {effect_id}"
    )
    .select_as::<Row>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))?;
    let steps = row.steps();
    row.start(steps).await
}

/// Runs `steps` of a row of `kind = 'placed'` that failed or never began again, inside the caller's transaction, which
/// locked it. It is a new attempt: a run that comes back late finds itself replaced.
///
/// # Errors
///
/// Database or queue failures.
///
/// AI-DLC: unit storefront · story US-SADM-003
pub(super) async fn retry(tx: &mut Transaction<'_>, effect_id: i64, steps: Vec<String>) -> laravel::Result<()> {
    let hooks = serde_json::to_string(&steps)?;
    let row = db::query!(
        tx,
        "UPDATE gp247_shop_order_effect SET status = 'pending', hooks = {hooks}, failed_hooks = '[]', error = NULL,
                run_id = NULL, attempt = attempt + 1, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {effect_id}
         RETURNING id, order_id, store_id, hooks, attempt, payload"
    )
    .select_as::<Row>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))?;
    row.start(steps).await
}

/// Language order `order_id` was placed in; blank when it was not placed on the storefront.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-SADM-003
pub async fn language_of(order_id: &str) -> laravel::Result<String> {
    let payload = db::query!(
        "SELECT COALESCE(payload, '') FROM gp247_shop_order_effect WHERE order_id = {order_id} AND kind = {KIND_PLACED}"
    )
    .scalar::<String>()
    .await?
    .unwrap_or_default();
    Ok(serde_json::from_str::<Payload>(&payload).unwrap_or_default().locale)
}

/// Claims the one `purchase` tracking event of order `order_id`: `true` the first time it is asked for once the order
/// counts as sold — placed, or paid when it waited for a gateway — and never again, on any browser.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-commerce-tracking-events
pub async fn claim_purchase(order_id: &str) -> laravel::Result<bool> {
    Ok(db::query!(
        "UPDATE gp247_shop_order_effect SET purchase_reported_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE order_id = {order_id} AND kind = {KIND_PLACED} AND status <> 'waiting' AND purchase_reported_at IS NULL"
    )
    .update()
    .await?
        > 0)
}

/// Gives the claim of [`claim_purchase`] back: the page that was to report the sale of order `order_id` was not drawn.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-commerce-tracking-events
pub async fn unclaim_purchase(order_id: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE gp247_shop_order_effect SET purchase_reported_at = NULL
         WHERE order_id = {order_id} AND kind = {KIND_PLACED}"
    )
    .update()
    .await?;
    Ok(())
}
