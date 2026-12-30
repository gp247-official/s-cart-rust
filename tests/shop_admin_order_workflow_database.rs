//! Feature-Test (app level): the side effects of an order status change run on the database workflow store the site uses
//! — the app's migration holds the run and its steps, a hook that was down is tried again from where it stopped once the
//! scheduled recovery finds the run due, and the hooks already told are not told twice.
// @aidlc-unit shop-admin
// @aidlc-story US-shop-admin-order-side-effects-durable
// @aidlc-adr ADR-shop-admin-order-status-durable-workflow

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::hooks::HookFuture;
use gp247_shop::shop_admin::application::order::effects::{retry, warnings};
use gp247_shop::shop_admin::application::order::hooks::{OrderStatusHook, StatusChange, order_hooks};
use gp247_shop::shop_admin::application::order::status::change_status;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

static TOLD: AtomicU32 = AtomicU32::new(0);
static TRIED: AtomicU32 = AtomicU32::new(0);

/// A plugin told of every change, and one that is down the first time.
struct Hook {
    key: &'static str,
    calls: &'static AtomicU32,
    failures: u32,
}

impl OrderStatusHook for Hook {
    fn key(&self) -> &str {
        self.key
    }

    fn on_status_changed<'a>(&'a self, _change: &'a StatusChange) -> HookFuture<'a, ()> {
        Box::pin(async move {
            if self.calls.fetch_add(1, Ordering::SeqCst) < self.failures {
                return Err(laravel::Error::msg("the service is down"));
            }
            Ok(())
        })
    }
}

struct Hooks;

impl ServiceProvider for Hooks {
    fn config(&self, config: &mut Config, _env: &Env) {
        order_hooks(config)
            .status_hook(Arc::new(Hook {
                key: "crm",
                calls: &TOLD,
                failures: 0,
            }))
            .status_hook(Arc::new(Hook {
                key: "erp",
                calls: &TRIED,
                failures: 1,
            }));
    }

    fn register(&self, _app: &mut Registrar) {}
}

fn create_app() -> Application {
    app::testing::configure()
        .with_env("WORKFLOW_STORE", "database")
        .with_providers(|providers| {
            providers.add(Hooks);
        })
        .create()
}

/// Number of rows of the workflow tables: `(runs, steps)`.
async fn stored() -> (i64, i64) {
    db::query!("SELECT (SELECT count(*) FROM workflow_runs), (SELECT count(*) FROM workflow_steps)")
        .select_as()
        .await
        .unwrap()
        .into_iter()
        .next()
        .unwrap()
}

/// Order `id` in status New.
async fn an_order(id: &str) {
    assert_test_database().await;
    for (status, name) in [(1, "New"), (2, "Processing")] {
        db::query!(
            "INSERT INTO gp247_shop_order_status (id, name) VALUES ({status}, {name}) ON CONFLICT (id) DO NOTHING"
        )
        .insert()
        .await
        .unwrap();
    }
    db::query!(
        "INSERT INTO gp247_shop_order (id, customer_id, currency, exchange_rate, first_name, subtotal, total, balance, received, status, shipping_status, payment_status, store_id, created_at)
         VALUES ({id}, '0', 'USD', 1, 'Ann', 0, 0, 0, 0, 1, 1, 1, '1', LOCALTIMESTAMP(0))"
    )
    .insert()
    .await
    .unwrap();
}

/// Moves order `id` to Processing.
async fn change(id: &str) {
    let owner = WriteContext::admin(StoreId::parse("1").unwrap(), "AU-owner", true);
    change_status(&owner, id, 2, None).await.unwrap().unwrap();
}

#[laravel::test(app = create_app)]
async fn side_effects_survive_in_the_database_and_finish_after_a_recovery(app: Application) {
    an_order("OD-WF").await;
    let effect = async || -> String {
        db::query!("SELECT status FROM gp247_shop_order_effect WHERE order_id = 'OD-WF'")
            .scalar()
            .await
            .unwrap()
            .unwrap()
    };

    change("OD-WF").await;

    let (runs, steps) = stored().await;
    assert_eq!(runs, 1);
    assert!(steps >= 1, "the step already done is recorded");
    assert_ne!(effect().await, "done", "one plugin is still down");

    app.travel(11.seconds());
    app.command_args(["workflow:recover"]).await.assert_successful();

    assert_eq!(effect().await, "done");
    assert_eq!(TOLD.load(Ordering::SeqCst), 1, "a step that succeeded is not run again");
    assert_eq!(TRIED.load(Ordering::SeqCst), 2);
}

/// Orders a plugin was told about, one entry each time.
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// One plugin that is told of every change and is never down.
struct OneHook;

impl OrderStatusHook for OneHook {
    fn key(&self) -> &str {
        "crm"
    }

    fn on_status_changed<'a>(&'a self, change: &'a StatusChange) -> HookFuture<'a, ()> {
        Box::pin(async move {
            SEEN.lock().unwrap().push(change.order_id.clone());
            Ok(())
        })
    }
}

/// How often the plugin was told about order `id`.
fn told_about(id: &str) -> usize {
    SEEN.lock().unwrap().iter().filter(|seen| *seen == id).count()
}

impl ServiceProvider for OneHook {
    fn config(&self, config: &mut Config, _env: &Env) {
        order_hooks(config).status_hook(Arc::new(OneHook));
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The application as a site runs it: the work waits in the database for a worker.
fn with_a_queue() -> Application {
    app::testing::configure()
        .with_env("WORKFLOW_STORE", "database")
        .with_env("QUEUE_CONNECTION", "database")
        .with_providers(|providers| {
            providers.add(OneHook);
        })
        .create()
}

/// Jobs waiting for a worker.
async fn waiting_jobs() -> i64 {
    db::query!("SELECT count(*) FROM jobs")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap()
}

/// The queue loses everything in it, as after `queue:clear` or a queue store that was emptied.
async fn lose_the_queue() {
    db::query!("DELETE FROM jobs").delete().await.unwrap();
}

/// The scheduled recovery; how many jobs it put back.
async fn recovered(app: &Application) -> i64 {
    let before = waiting_jobs().await;
    app.command_args(["workflow:recover"]).await.assert_successful();
    waiting_jobs().await - before
}

/// A worker, until nothing is waiting.
async fn worker(app: &Application) {
    app.command("queue:work database --stop-when-empty")
        .await
        .assert_successful();
}

/// State and attempt of the side effects.
async fn effect_row() -> (String, i32) {
    db::query!("SELECT status, attempt FROM gp247_shop_order_effect")
        .select_as()
        .await
        .unwrap()
        .into_iter()
        .next()
        .unwrap()
}

/// Work the queue lost comes back by itself, once it is certain that it is not merely waiting in a busy queue.
#[laravel::test(app = with_a_queue)]
async fn side_effects_lost_by_the_queue_are_recovered_after_a_quarter_of_an_hour(app: Application) {
    an_order("OD-LOST").await;
    change("OD-LOST").await;
    assert_eq!(waiting_jobs().await, 1);
    lose_the_queue().await;

    app.travel(14.minutes());
    assert_eq!(recovered(&app).await, 0, "it may still be waiting in a busy queue");
    app.travel(2.minutes());
    assert_eq!(recovered(&app).await, 1);

    worker(&app).await;
    assert_eq!(effect_row().await, ("done".to_string(), 1));
    assert_eq!(told_about("OD-LOST"), 1);
}

/// Work whose worker was killed does not wait for that: the next recovery takes it up.
#[laravel::test(app = with_a_queue)]
async fn side_effects_of_a_killed_worker_are_recovered_at_once(app: Application) {
    an_order("OD-KILLED").await;
    change("OD-KILLED").await;
    lose_the_queue().await;
    db::query!(
        "UPDATE workflow_runs SET status = 'running', leased_until = (now() AT TIME ZONE 'UTC') - interval '1 second'"
    )
    .update()
    .await
    .unwrap();

    assert_eq!(recovered(&app).await, 1);

    worker(&app).await;
    assert_eq!(effect_row().await, ("done".to_string(), 1));
    assert_eq!(told_about("OD-KILLED"), 1);
}

/// Side effects run again by hand take the place of the run that was stuck: when that one comes back, it tells no plugin
/// a second time and leaves the outcome alone.
#[laravel::test(app = with_a_queue)]
async fn side_effects_run_again_by_hand_are_not_repeated_by_the_stuck_run(app: Application) {
    an_order("OD-AGAIN").await;
    change("OD-AGAIN").await;
    lose_the_queue().await;
    db::query!("UPDATE gp247_shop_order_effect SET updated_at = updated_at - interval '6 minutes'")
        .update()
        .await
        .unwrap();
    let store = StoreId::parse("1").unwrap();
    let stuck = warnings("OD-AGAIN").await.unwrap();
    retry(&store, "OD-AGAIN", stuck[0].id).await.unwrap().unwrap();
    worker(&app).await;
    assert_eq!(effect_row().await, ("done".to_string(), 2));
    assert_eq!(told_about("OD-AGAIN"), 1);

    app.travel(16.minutes());
    assert_eq!(recovered(&app).await, 1, "the stuck run comes back");
    db::query!("UPDATE gp247_shop_order_effect SET run_id = 'the-new-run'")
        .update()
        .await
        .unwrap();
    worker(&app).await;

    let unfinished = db::query!("SELECT count(*) FROM workflow_runs WHERE status <> 'completed'")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(unfinished, Some(0), "the stuck run came to its end");
    assert_eq!(told_about("OD-AGAIN"), 1, "the plugin was told once");
    assert_eq!(effect_row().await, ("done".to_string(), 2));
    let run_id = db::query!("SELECT run_id FROM gp247_shop_order_effect")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(run_id.as_deref(), Some("the-new-run"));
}

/// A run saved by a version of S-Cart that did not number its runs still tells the plugins.
#[laravel::test(app = with_a_queue)]
async fn a_run_saved_before_runs_were_numbered_is_finished(app: Application) {
    an_order("OD-BEFORE").await;
    change("OD-BEFORE").await;
    db::query!("UPDATE workflow_runs SET input = (input::jsonb - 'attempt')::text")
        .update()
        .await
        .unwrap();

    worker(&app).await;

    assert_eq!(effect_row().await, ("done".to_string(), 1));
    assert_eq!(told_about("OD-BEFORE"), 1);
}
