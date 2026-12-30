//! Feature-Test: side effects of a status change run after the commit as a durable workflow — every plugin hook is a
//! recorded step retried with backoff, a hook that keeps failing leaves the order changed with a warning and a history
//! line, and the administrator can run the failed hooks again; the stock is never moved by the workflow.
// @aidlc-unit shop-admin
// @aidlc-story US-shop-admin-order-side-effects-durable
// @aidlc-adr ADR-shop-admin-order-status-durable-workflow

mod support;

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::order::effects::{OrderStatusEffects, retry, warnings};
use gp247_shop::shop_admin::application::order::hooks::StatusChange;
use gp247_shop::shop_admin::application::order::status::{StatusOutcome, change_status};
use gp247_shop::shop_admin::domain::order::status::{CANCELED, DONE, NEW, PROCESSING};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::workflow;
use support::order::{ROOT, admin_context, effects, history, hook_calls, order, product, statuses, stock, with_hooks};

fn no_hooks() -> Application {
    with_hooks(vec![])
}

fn flaky() -> Application {
    with_hooks(vec![("crm", 1), ("erp", 0)])
}

fn broken() -> Application {
    with_hooks(vec![("crm", 0), ("ledger", u32::MAX), ("erp", 0)])
}

/// The effect row of the last change of `id`.
async fn effect_id(id: &str) -> i64 {
    laravel::db::query!("SELECT max(id) FROM gp247_shop_order_effect WHERE order_id = {id}")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap()
}

#[laravel::test(app = no_hooks)]
async fn without_plugins_the_side_effects_of_a_change_complete_after_the_commit() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "FX", "5").await;
    let id = order(ROOT, "OD-FX", NEW, &[(&shirt, "1", "10")]).await;

    let outcome = change_status(&admin_context(ROOT), &id, PROCESSING, None)
        .await
        .unwrap()
        .unwrap();

    assert!(matches!(outcome, StatusOutcome::Changed { .. }));
    assert_eq!(effects(&id).await, vec![("done".to_string(), "[]".to_string(), 1)]);
    assert!(warnings(&id).await.unwrap().is_empty());
}

#[laravel::test(app = flaky)]
async fn a_change_starts_one_workflow_telling_every_plugin_hook() {
    assert_test_database().await;
    statuses().await;
    let workflows = workflow::fake();
    let shirt = product(ROOT, "FX2", "5").await;
    let id = order(ROOT, "OD-FX2", PROCESSING, &[(&shirt, "1", "10")]).await;

    change_status(&admin_context(ROOT), &id, DONE, None)
        .await
        .unwrap()
        .unwrap();

    workflows.assert_started_times::<OrderStatusEffects>(1);
    workflows.assert_started_where::<OrderStatusEffects>(|run| {
        run.change.order_id == id && run.change.new == DONE && run.hooks == ["crm", "erp"]
    });
    assert_eq!(effects(&id).await[0].0, "pending");
}

#[laravel::test(app = flaky)]
async fn a_hook_that_fails_once_is_retried_and_the_effect_completes(app: Application) {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "FX3", "5").await;
    let id = order(ROOT, "OD-FX3", PROCESSING, &[(&shirt, "1", "10")]).await;
    let fake = workflow::fake();
    change_status(&admin_context(ROOT), &id, DONE, None)
        .await
        .unwrap()
        .unwrap();
    drop(fake);
    let effect = effect_id(&id).await;

    let run = app
        .workflow(OrderStatusEffects {
            effect_id: effect,
            change: StatusChange {
                order_id: id.clone(),
                store_id: ROOT.into(),
                old: PROCESSING,
                new: DONE,
                settlement: gp247_shop::shop_admin::domain::order::status::settlement(PROCESSING, DONE),
                event: "order-status-1".into(),
            },
            hooks: vec!["crm".into(), "erp".into()],
            attempt: 1,
        })
        .await;
    run.assert_retrying("hook crm");
    app.travel(11.seconds());
    run.advance().await.assert_completed();

    run.assert_step_tries("hook crm", 2);
    assert_eq!(effects(&id).await[0].0, "done");
    assert_eq!(
        hook_calls(&id),
        vec!["crm 2>5", "crm 2>5", "crm finished", "erp 2>5", "erp finished"]
    );
}

#[laravel::test(app = broken)]
async fn a_hook_that_keeps_failing_leaves_a_warning_and_can_be_run_again(app: Application) {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "FX4", "5").await;
    let id = order(ROOT, "OD-FX4", NEW, &[(&shirt, "2", "10")]).await;
    let fake = workflow::fake();
    change_status(&admin_context(ROOT), &id, CANCELED, None)
        .await
        .unwrap()
        .unwrap();
    drop(fake);
    let stock_after_cancel = stock(&shirt).await;
    let effect = effect_id(&id).await;

    let run = app
        .workflow(OrderStatusEffects {
            effect_id: effect,
            change: StatusChange {
                order_id: id.clone(),
                store_id: ROOT.into(),
                old: NEW,
                new: CANCELED,
                settlement: None,
                event: "order-status-1".into(),
            },
            hooks: vec!["crm".into(), "ledger".into(), "erp".into()],
            attempt: 1,
        })
        .await;
    for wait in [11.seconds(), 61.seconds(), 601.seconds(), 601.seconds()] {
        app.travel(wait);
        run.advance().await;
    }
    run.assert_failed();

    assert_eq!(
        stock(&shirt).await,
        stock_after_cancel,
        "the workflow never moves stock"
    );
    assert_eq!(
        effects(&id).await,
        vec![("failed".to_string(), r#"["ledger","erp"]"#.to_string(), 1)]
    );
    assert_eq!(
        history(&id).await.last().map(String::as_str),
        Some("Side effects failed: ledger, erp")
    );
    let shown = warnings(&id).await.unwrap();
    assert_eq!(shown.len(), 1);
    assert!(shown[0].error.as_deref().unwrap_or_default().contains("ledger is down"));

    let workflows = workflow::fake();
    let store = StoreId::parse(ROOT).unwrap();
    retry(&store, &id, effect).await.unwrap().unwrap();
    workflows
        .assert_started_where::<OrderStatusEffects>(|run| run.hooks == ["ledger", "erp"] && run.effect_id == effect);
    assert_eq!(effects(&id).await, vec![("pending".to_string(), "[]".to_string(), 2)]);
    assert!(
        retry(&store, &id, effect).await.is_err(),
        "only a failed effect runs again"
    );
}

#[laravel::test(app = no_hooks)]
async fn a_side_effect_stuck_pending_can_be_run_again_after_five_minutes() {
    assert_test_database().await;
    let shirt = product(ROOT, "STUCK", "5").await;
    let id = order(ROOT, "OD-STUCK", NEW, &[(&shirt, "1", "10")]).await;
    let effect: i64 = laravel::db::query!(
        "INSERT INTO gp247_shop_order_effect (order_id, store_id, kind, old_status, new_status, status, hooks, failed_hooks, attempt, created_at, updated_at)
         VALUES ({id}, '1', 'status', 1, 2, 'pending', '[]', '[]', 1, LOCALTIMESTAMP(0) - interval '1 hour', LOCALTIMESTAMP(0) - interval '1 hour') RETURNING id"
    )
    .scalar()
    .await
    .unwrap()
    .unwrap();
    let store = StoreId::parse(ROOT).unwrap();

    assert!(warnings(&id).await.unwrap()[0].stale);
    retry(&store, &id, effect).await.unwrap().unwrap();

    assert_eq!(effects(&id).await, vec![("done".to_string(), "[]".to_string(), 2)]);
}

/// Running a change again while it waits between two tries never repeats what a plugin already did, and every run gives the
/// plugins the same name for the change.
#[laravel::test(app = broken)]
async fn running_a_waiting_change_again_leaves_out_what_is_done(app: Application) {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "FX6", "5").await;
    let id = order(ROOT, "OD-FX6", NEW, &[(&shirt, "1", "10")]).await;
    let fake = workflow::fake();
    change_status(&admin_context(ROOT), &id, CANCELED, None)
        .await
        .unwrap()
        .unwrap();
    let effect = effect_id(&id).await;
    let event = format!("order-status-{effect}");
    fake.assert_started_where::<OrderStatusEffects>(|run| run.change.event == event);
    drop(fake);
    let run = app
        .workflow(OrderStatusEffects {
            effect_id: effect,
            change: StatusChange {
                order_id: id.clone(),
                store_id: ROOT.into(),
                old: NEW,
                new: CANCELED,
                settlement: None,
                event: event.clone(),
            },
            hooks: vec!["crm".into(), "ledger".into(), "erp".into()],
            attempt: 1,
        })
        .await;
    run.assert_retrying("hook ledger");
    laravel::db::query!(
        "UPDATE gp247_shop_order_effect SET updated_at = updated_at - interval '6 minutes' WHERE id = {effect}"
    )
    .update()
    .await
    .unwrap();
    let again = workflow::fake();
    retry(&StoreId::parse(ROOT).unwrap(), &id, effect)
        .await
        .unwrap()
        .unwrap();
    again.assert_started_where::<OrderStatusEffects>(|run| run.hooks == ["ledger", "erp"] && run.change.event == event);
}
