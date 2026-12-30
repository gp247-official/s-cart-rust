//! Framework behaviour an update without closing the shop relies on, checked again at every framework upgrade: work that
//! waits in the queue while the versions change is done by the other version.

use laravel::db;
use laravel::mail::{self, Message};
use laravel::testing::prelude::*;

/// The application as a site runs it: the work waits in the database for a worker.
fn with_a_queue() -> Application {
    app::testing::configure()
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

/// A queued letter carries how often it is tried (since 0.6), as often as before. One that was queued by an earlier
/// version does not, and is sent all the same.
#[laravel::test(app = with_a_queue)]
async fn a_letter_queued_by_an_earlier_version_is_sent(app: Application) {
    gp247_core::testing::assert_test_database().await;
    mail::to("ann@example.test")
        .queue(Message::new().subject("Hello").text("Hi"))
        .await
        .expect("queued");
    let payload = db::query!("SELECT payload FROM jobs")
        .scalar::<String>()
        .await
        .expect("jobs")
        .expect("one job");
    let mut payload: serde_json::Value = serde_json::from_str(&payload).expect("JSON");
    let retries = payload.as_object_mut().expect("an object").remove("retries");
    assert_eq!(retries.expect("since 0.6")["tries"], 3);

    let earlier = payload.to_string();
    db::query!("UPDATE jobs SET payload = {earlier}")
        .update()
        .await
        .expect("jobs");
    app.command("queue:work database --stop-when-empty")
        .await
        .assert_successful();

    let left = db::query!("SELECT (SELECT count(*) FROM jobs) + (SELECT count(*) FROM failed_jobs)")
        .scalar::<i64>()
        .await
        .expect("count");
    assert_eq!(left, Some(0));
}
