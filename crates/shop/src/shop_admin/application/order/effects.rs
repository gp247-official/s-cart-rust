//! Side effects of an order status change, run after the commit by the framework's durable workflow
//! (ADR-shop-admin-order-status-durable-workflow decisions 2 and 4): each plugin hook is one recorded step retried with
//! backoff, the outcome is kept per order in `gp247_shop_order_effect`, and failed hooks can be run again.
// @aidlc-unit shop-admin
// @aidlc-story US-shop-admin-order-side-effects-durable
// @aidlc-adr ADR-shop-admin-order-status-durable-workflow

use gp247_core::kernel::StoreId;
use laravel::db::{self, Transaction};
use laravel::queue::Queueable;
use laravel::time::ToSpan;
use laravel::workflow::{Run, StepFailed, workflow};

use super::OrderOutcome;
use super::hooks::{StatusChange, registered_order_hooks};
use super::placed::{self, KIND_PLACED};
use super::record::append_history;
use crate::shop_admin::domain::order::history::side_effects_failed;

/// Registered name of the workflow — never rename it while runs may be in flight.
pub const WORKFLOW: &str = "shop.order.status_effects";
/// Kind of an effect row started by a status change.
pub const KIND_STATUS: &str = "status";
/// Tries of each hook step (NFR-AVAIL-background-reliability: at most five).
pub const HOOK_TRIES: u32 = 5;
/// Longest error text kept on an effect row.
const ERROR_MAX: usize = 500;

/// The side effects of one status change.
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
#[derive(Debug, Clone, Queueable)]
pub struct OrderStatusEffects {
    /// Row of `gp247_shop_order_effect`.
    pub effect_id: i64,
    /// The change hooks are told about.
    pub change: StatusChange,
    /// Keys of the hooks to run, in order.
    pub hooks: Vec<String>,
    /// Attempt of the row this run is; `0` in a run saved before runs were numbered.
    #[serde(default)]
    pub attempt: i32,
}

#[workflow(name = "shop.order.status_effects")]
impl OrderStatusEffects {
    async fn handle(self, run: &Run) -> laravel::Result<()> {
        let run_id = run.id().to_string();
        run.step("record run", record_run(self.effect_id, self.attempt, run_id))
            .await?;
        for (position, key) in self.hooks.iter().enumerate() {
            let left = self.hooks[position + 1..].to_vec();
            run.step(
                format!("hook {key}"),
                call_hook(self.effect_id, self.attempt, key.clone(), left, self.change.clone()),
            )
            .tries(HOOK_TRIES)
            .backoff([10.seconds(), 1.minutes(), 10.minutes()])
            .await?;
        }
        run.step("record done", record_done(self.effect_id, self.attempt))
            .await?;
        Ok(())
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        record_failure(&self, error).await
    }
}

/// Whether a later attempt took the place of `attempt`: an administrator ran the side effects of a stuck run again, and
/// then that run came back.
pub(super) async fn is_replaced(effect_id: i64, attempt: i32) -> laravel::Result<bool> {
    let current = db::query!("SELECT attempt FROM gp247_shop_order_effect WHERE id = {effect_id}")
        .scalar::<i32>()
        .await?;
    Ok(attempt != 0 && current.is_some_and(|current| current != attempt))
}

/// Calls one hook and keeps the ones `left` after it, so that running a stuck change again never repeats this one. A hook no
/// longer registered (plugin removed) is skipped, and so is every hook of a run that was replaced: the later one tells the
/// plugins.
async fn call_hook(
    effect_id: i64,
    attempt: i32,
    key: String,
    left: Vec<String>,
    mut change: StatusChange,
) -> laravel::Result<()> {
    // A run saved before changes had a name.
    if change.event.is_empty() {
        change.event = event_name(effect_id);
    }
    if is_replaced(effect_id, attempt).await? {
        tracing::info!(hook = %key, order = %change.order_id, attempt, "the side effects were run again; skipped");
        return Ok(());
    }
    let hooks = registered_order_hooks().await?;
    let Some(hook) = hooks.status_hook_named(&key) else {
        tracing::warn!(hook = %key, order = %change.order_id, "an order status hook is no longer registered; skipped");
        return Ok(());
    };
    hook.on_status_changed(&change).await?;
    if let Some(settlement) = change.settlement {
        hook.on_settlement(&change, settlement).await?;
    }
    let left = serde_json::to_string(&left)?;
    db::query!(
        "UPDATE gp247_shop_order_effect SET hooks = {left}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {effect_id} AND ({attempt} = 0 OR attempt = {attempt})"
    )
    .update()
    .await?;
    Ok(())
}

/// The lasting name of the change behind effect `effect_id` ([`StatusChange::event`]).
fn event_name(effect_id: i64) -> String {
    format!("order-status-{effect_id}")
}

/// Keeps the run id on the effect row, unless a later attempt has it.
async fn record_run(effect_id: i64, attempt: i32, run_id: String) -> laravel::Result<()> {
    db::query!(
        "UPDATE gp247_shop_order_effect SET run_id = {run_id}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {effect_id} AND ({attempt} = 0 OR attempt = {attempt})"
    )
    .update()
    .await?;
    Ok(())
}

/// Marks the effect row done, unless a later attempt has it.
async fn record_done(effect_id: i64, attempt: i32) -> laravel::Result<()> {
    db::query!(
        "UPDATE gp247_shop_order_effect SET status = 'done', failed_hooks = '[]', error = NULL,
                updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {effect_id} AND ({attempt} = 0 OR attempt = {attempt})"
    )
    .update()
    .await?;
    Ok(())
}

/// Hooks that did not complete when the run failed at step `step`: the failing hook and every hook after it (none
/// when the run failed outside the hooks).
pub fn unfinished_hooks(hooks: &[String], step: Option<&str>) -> Vec<String> {
    let Some(key) = step.and_then(|s| s.strip_prefix("hook ")) else {
        return match step {
            Some("record run") => hooks.to_vec(),
            _ => Vec::new(),
        };
    };
    hooks
        .iter()
        .position(|h| h == key)
        .map_or_else(Vec::new, |at| hooks[at..].to_vec())
}

/// Keeps the failure on the effect row and writes one history line, unless a later attempt has the row.
async fn record_failure(effects: &OrderStatusEffects, error: &laravel::Error) -> laravel::Result<()> {
    let failed_step = error.downcast_ref::<StepFailed>();
    let unfinished = unfinished_hooks(&effects.hooks, failed_step.map(StepFailed::step));
    let text: String = failed_step
        .map_or_else(|| error.to_string(), |f| format!("{}: {}", f.step(), f.error()))
        .chars()
        .filter(|c| !c.is_control())
        .take(ERROR_MAX)
        .collect();
    let failed = serde_json::to_string(&unfinished)?;
    let (effect_id, attempt) = (effects.effect_id, effects.attempt);
    let order_id = effects.change.order_id.clone();
    let status = effects.change.new;
    db::transaction(async |tx| {
        let recorded = db::query!(
            tx,
            "UPDATE gp247_shop_order_effect SET status = 'failed', failed_hooks = {failed}, error = {text},
                    updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
             WHERE id = {effect_id} AND ({attempt} = 0 OR attempt = {attempt})"
        )
        .update()
        .await?;
        if recorded == 0 {
            return Ok(());
        }
        append_history(tx, &order_id, &side_effects_failed(&unfinished), "0", status).await?;
        Ok(())
    })
    .await
}

/// Records a pending effect row and starts its workflow when the surrounding transaction commits.
///
/// # Errors
///
/// Database or queue failures.
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
pub async fn start(
    tx: &mut Transaction<'_>,
    change: StatusChange,
    history_id: &str,
    hooks: Vec<String>,
) -> laravel::Result<i64> {
    let payload = serde_json::to_string(&hooks)?;
    let (order_id, store_id, old, new) = (&change.order_id, &change.store_id, change.old, change.new);
    let effect_id = db::query!(
        tx,
        "INSERT INTO gp247_shop_order_effect (order_id, store_id, history_id, kind, old_status, new_status, status, hooks,
             failed_hooks, attempt, created_at, updated_at)
         VALUES ({order_id}, {store_id}, {history_id}, {KIND_STATUS}, {old}, {new}, 'pending', {payload}, '[]', 1,
             (now() AT TIME ZONE 'UTC')::timestamp(0), (now() AT TIME ZONE 'UTC')::timestamp(0))
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::Error::msg("the order effect row was not created"))?;
    let key = format!("shop.order.{order_id}.effect.{effect_id}.1");
    OrderStatusEffects {
        effect_id,
        change: StatusChange {
            event: event_name(effect_id),
            ..change
        },
        hooks,
        attempt: 1,
    }
    .start()
    .unique(key)
    .await?;
    Ok(effect_id)
}

/// An effect row as the order screen shows it.
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct EffectView {
    /// Row id.
    pub id: i64,
    /// `status` (a status change) or `placed` (an order placed on the storefront).
    pub kind: String,
    /// `pending`, `done` or `failed`.
    pub status: String,
    /// Status before the change.
    pub old_status: i32,
    /// Status after the change.
    pub new_status: i32,
    /// Hooks still to run (JSON list).
    pub failed_hooks: String,
    /// Error of the last failure.
    pub error: Option<String>,
    /// Attempt number.
    pub attempt: i32,
    /// Still pending after five minutes.
    pub stale: bool,
}

/// Effects the order screen warns about: failed ones and pending ones older than five minutes. A placed order whose run
/// began is not one of them: it tries each message again by itself for longer than that, and says so when it gives up.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
pub async fn warnings(order_id: &str) -> laravel::Result<Vec<EffectView>> {
    db::query!(
        "SELECT id, kind, status, old_status, new_status, failed_hooks, error, attempt,
                (status = 'pending') AS stale
         FROM gp247_shop_order_effect
         WHERE order_id = {order_id}
           AND (status = 'failed' OR (status = 'pending' AND updated_at < (now() AT TIME ZONE 'UTC') - interval '5 minutes'
                                      AND (kind <> {KIND_PLACED} OR run_id IS NULL)))
         ORDER BY id DESC LIMIT 20"
    )
    .select_as::<EffectView>()
    .await
}

/// Runs the unfinished hooks of a failed effect of order `order_id` in `store` again, as a new run.
///
/// # Errors
///
/// Outer: database or queue failures, `404` for an effect that is not this order's or not failed.
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
pub async fn retry(store: &StoreId, order_id: &str, effect_id: i64) -> laravel::Result<OrderOutcome<()>> {
    #[derive(db::FromRow)]
    struct Failed {
        kind: String,
        old_status: i32,
        new_status: i32,
        failed_hooks: String,
        hooks: String,
        attempt: i32,
        stale: bool,
    }
    let store_id = store.as_str();
    db::transaction(async |tx| {
        let row = db::query!(
            tx,
            "SELECT e.kind, e.old_status, e.new_status, e.failed_hooks, e.hooks, e.attempt, (e.status = 'pending') AS stale FROM gp247_shop_order_effect e
             JOIN gp247_shop_order o ON o.id = e.order_id AND o.store_id = {store_id}
             WHERE e.id = {effect_id} AND e.order_id = {order_id}
               AND (e.status = 'failed' OR (e.status = 'pending' AND e.updated_at < (now() AT TIME ZONE 'UTC') - interval '5 minutes'
                                            AND (e.kind <> {KIND_PLACED} OR e.run_id IS NULL)))
             FOR UPDATE OF e"
        )
        .select_as::<Failed>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?;
        // WHY the kept hooks for a stale pending effect: its run never started, or still waits between two tries; those that
        // finished are no longer among them.
        let failed: Vec<String> = serde_json::from_str(&row.failed_hooks).unwrap_or_default();
        let hooks = if row.stale {
            serde_json::from_str(&row.hooks).unwrap_or_default()
        } else {
            failed
        };
        if row.kind == KIND_PLACED {
            placed::retry(tx, effect_id, hooks).await?;
            return Ok(Ok(()));
        }
        let attempt = row.attempt + 1;
        let payload = serde_json::to_string(&hooks)?;
        db::query!(
            tx,
            "UPDATE gp247_shop_order_effect SET status = 'pending', hooks = {payload}, failed_hooks = '[]', error = NULL,
                    attempt = {attempt}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
             WHERE id = {effect_id}"
        )
        .update()
        .await?;
        let change = StatusChange {
            order_id: order_id.to_string(),
            store_id: store_id.to_string(),
            old: row.old_status,
            new: row.new_status,
            settlement: crate::shop_admin::domain::order::status::settlement(row.old_status, row.new_status),
            event: event_name(effect_id),
        };
        OrderStatusEffects {
            effect_id,
            change,
            hooks,
            attempt,
        }
        .start()
        .unique(format!("shop.order.{order_id}.effect.{effect_id}.{attempt}"))
        .await?;
        Ok(Ok(()))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_hook_and_the_hooks_after_it_are_left_to_run_again() {
        let hooks = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(unfinished_hooks(&hooks, Some("hook b")), vec!["b", "c"]);
        assert_eq!(unfinished_hooks(&hooks, Some("record run")), hooks);
        assert!(unfinished_hooks(&hooks, Some("record done")).is_empty());
        assert!(unfinished_hooks(&hooks, None).is_empty());
        assert!(unfinished_hooks(&hooks, Some("hook gone")).is_empty());
    }
}
