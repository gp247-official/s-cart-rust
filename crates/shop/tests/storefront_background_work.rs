//! Feature-Test: work that a queue worker was doing when it was killed (power cut, out of memory, `kill -9`) is finished
//! by the next worker. The framework hands such a job out again after a minute and counts the broken run as a try.
// @aidlc-unit storefront
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-story US-storefront-product-search-index
// @aidlc-story US-SADM-product-search-settings
// @aidlc-story US-LW-password-change-revokes-api-sessions
// @aidlc-adr ADR-storefront-product-search-index

mod support;

use std::time::Duration;

use gp247_core::kernel::Locale;
use gp247_shop::storefront::application::customer_auth::password_reset;
use gp247_shop::storefront::application::mail::AccountMailKind;
use gp247_shop::storefront::application::search_state::{IndexState, KEY_CURSOR, KEY_STATE, put, status};
use gp247_shop::storefront::infrastructure::customer_jobs::SendResetLink;
use gp247_shop::storefront::infrastructure::jobs::{
    IndexProducts, REBUILD_LOCK, RebuildSlice, SliceOutcome, catch_up, rebuild_part,
};
use laravel::db;
use laravel::testing::prelude::*;
use support::customer::{customer, customers_ready, letter_link};
use support::storefront::{ROOT, index_ready, product, shop_ready};

/// Tests run queued work at once; these keep it in the database, as a site does.
fn with_a_queue() -> Application {
    support::storefront::configure()
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

/// The tables of the queue belong to the application, not to this crate.
mod queue_tables {
    laravel::queue::tables!();
}

async fn queue_ready() {
    db::transaction(async |tx| queue_tables::migrate(tx).await)
        .await
        .expect("queue tables");
}

/// Leaves the only waiting job as a worker leaves it that took it more than a minute ago and was killed.
async fn killed_while_working() {
    let left =
        db::query!("UPDATE jobs SET attempts = 1, reserved_at = (now() AT TIME ZONE 'UTC') - interval '61 seconds'")
            .update()
            .await
            .expect("jobs");
    assert_eq!(left, 1, "one job was waiting");
}

/// The next worker, until nothing is waiting.
async fn next_worker(app: &Application) {
    app.command("queue:work database --stop-when-empty")
        .await
        .assert_successful();
    let given_up = db::query!("SELECT error FROM failed_jobs")
        .select_as::<String>()
        .await
        .expect("failed jobs");
    assert!(given_up.is_empty(), "given up: {given_up:?}");
}

/// A product that was saved just before the worker died can still be found.
#[laravel::test(app = with_a_queue)]
async fn a_saved_product_is_found_although_the_worker_died(app: Application) {
    shop_ready().await;
    queue_ready().await;
    index_ready().await;
    let id = product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    IndexProducts { ids: vec![id] }.dispatch().await.expect("queued");
    killed_while_working().await;
    next_worker(&app).await;
    app.get("/search?keyword=linen")
        .await
        .assert_ok()
        .assert_see("Linen shirt");
}

/// Building the index goes on after the last finished slice; it does not stay "building" for ever.
#[laravel::test(app = with_a_queue)]
async fn building_the_index_goes_on_after_the_worker_died(app: Application) {
    shop_ready().await;
    queue_ready().await;
    product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    product(ROOT, "wool-hat", "Wool hat", "15").await;
    put(KEY_STATE, Some(IndexState::Building.as_str()))
        .await
        .expect("state");
    put(KEY_CURSOR, None).await.expect("cursor");
    // The lock of the dead worker ran out: it lasts as long as the job is kept from others.
    laravel::cache::forget(REBUILD_LOCK).await.expect("lock");
    RebuildSlice {
        owner: "dead-worker".into(),
    }
    .dispatch()
    .await
    .expect("queued");
    killed_while_working().await;
    next_worker(&app).await;
    assert_eq!(status().await.expect("status").state, IndexState::Ready);
    app.get("/search?keyword=wool").await.assert_ok().assert_see("Wool hat");
}

/// Another rebuild that started meanwhile is left alone, and a finished one is not started again.
#[laravel::test(app = support::storefront::create)]
async fn a_job_that_comes_back_does_not_disturb_other_rebuilds(app: Application) {
    let _ = app;
    shop_ready().await;
    product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    let lock = Duration::from_secs(60);
    put(KEY_STATE, Some(IndexState::Building.as_str()))
        .await
        .expect("state");
    laravel::cache::put(REBUILD_LOCK, "someone-else", lock)
        .await
        .expect("lock");
    let answer = rebuild_part("dead-worker", lock).await.expect("part");
    assert_eq!(answer, SliceOutcome::LockLost);
    assert_eq!(status().await.expect("status").state, IndexState::Building);

    assert_eq!(
        rebuild_part("someone-else", lock).await.expect("part"),
        SliceOutcome::Done
    );
    assert_eq!(
        rebuild_part("dead-worker", lock).await.expect("part"),
        SliceOutcome::LockLost
    );
    let held: Option<String> = laravel::cache::get(REBUILD_LOCK).await.expect("lock");
    assert_eq!(held, None, "nothing was started again");
}

/// Long work is done in parts, so that no job runs into the time limit of the worker, however large the shop is.
#[laravel::test(app = support::storefront::create)]
async fn long_index_work_is_done_in_parts(app: Application) {
    let _ = app;
    shop_ready().await;
    product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    put(KEY_STATE, Some(IndexState::Building.as_str()))
        .await
        .expect("state");
    let part = rebuild_part("worker", Duration::ZERO).await.expect("part");
    assert_eq!(
        part,
        SliceOutcome::Continue("worker".into()),
        "time is up after one slice"
    );
    assert_eq!(
        rebuild_part("worker", Duration::ZERO).await.expect("part"),
        SliceOutcome::Done
    );

    db::query!("UPDATE gp247_shop_search_doc SET stale = 1")
        .update()
        .await
        .expect("stale");
    assert!(
        !catch_up(Duration::ZERO).await.expect("part"),
        "time is up after one batch"
    );
    assert!(catch_up(Duration::ZERO).await.expect("part"), "nothing is left");
}

/// Queues a reset link for `email`; returns what names the request.
async fn ask_for_a_link(email: &str) -> String {
    let job = SendResetLink {
        email: email.into(),
        locale: Locale::parse("en").expect("locale"),
    };
    job.dispatch().await.expect("queued").expect("waiting").to_string()
}

/// The links that work, as stored.
async fn links() -> Vec<String> {
    db::query!("SELECT token FROM gp247_shop_password_resets")
        .select_as()
        .await
        .expect("links")
}

/// Makes every link `minutes` older.
async fn time_passes(minutes: i32) {
    db::query!("UPDATE gp247_shop_password_resets SET created_at = created_at - make_interval(mins => {minutes}::int)")
        .update()
        .await
        .expect("older");
}

/// The customer gets a reset link although the worker died between making it and sending it, also when it was the last
/// one the address may be sent this hour.
#[laravel::test(app = with_a_queue)]
async fn a_reset_link_is_sent_although_the_worker_died(app: Application) {
    customers_ready().await;
    queue_ready().await;
    let mail = laravel::mail::fake();
    let email = "ann@example.test";
    customer(email).await;
    for earlier in ["one", "two", "three", "four"] {
        password_reset::issue(email, earlier, false)
            .await
            .expect("made")
            .expect("allowed");
        time_passes(10).await;
    }
    let request = ask_for_a_link(email).await;
    password_reset::issue(email, &request, false)
        .await
        .expect("made")
        .expect("the fifth");
    let unsent = links().await;
    killed_while_working().await;
    next_worker(&app).await;
    assert!(letter_link(&mail, AccountMailKind::Reset).is_some(), "no link was sent");
    let now = links().await;
    assert_eq!(now.len(), 1);
    assert_ne!(now, unsent, "nobody knows the link that was never sent");
}

/// While a request waited for the next worker, the customer asked again and got a link: that link goes on working, and no
/// second message comes.
#[laravel::test(app = with_a_queue)]
async fn a_link_the_customer_got_meanwhile_is_kept(app: Application) {
    customers_ready().await;
    queue_ready().await;
    let mail = laravel::mail::fake();
    let email = "ann@example.test";
    customer(email).await;
    ask_for_a_link(email).await;
    password_reset::issue(email, "asked again", false)
        .await
        .expect("made")
        .expect("allowed");
    time_passes(2).await;
    let received = links().await;
    killed_while_working().await;
    next_worker(&app).await;
    assert_eq!(links().await, received);
    assert!(letter_link(&mail, AccountMailKind::Reset).is_none());
}

/// An old link, from a request long before, does not keep the new one from being sent.
#[laravel::test(app = with_a_queue)]
async fn an_older_link_does_not_hold_back_a_request_answered_late(app: Application) {
    customers_ready().await;
    queue_ready().await;
    let mail = laravel::mail::fake();
    let email = "ann@example.test";
    customer(email).await;
    password_reset::issue(email, "long ago", false)
        .await
        .expect("made")
        .expect("allowed");
    time_passes(30).await;
    ask_for_a_link(email).await;
    killed_while_working().await;
    next_worker(&app).await;
    assert!(letter_link(&mail, AccountMailKind::Reset).is_some(), "no link was sent");
}
