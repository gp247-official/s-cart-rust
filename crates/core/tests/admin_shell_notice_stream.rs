//! Feature-Test: an open page of the admin area hears within a second that something new came — its own administrator's
//! and nobody else's — and the server limits the connections this takes.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

mod support;

use std::time::Duration;

use gp247_core::admin_shell::AdminUser;
use gp247_core::admin_shell::application::notice_hub::{HubLimits, NoticeHub};
use gp247_core::admin_shell::infrastructure::provider::NOTICE_TICK;
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use support::operations::administrator;

const STREAM: &str = "/gp247_admin/notice/stream";

/// A site whose streams end after a moment, so that a test can read one to its end.
struct ShortStreams;

impl ServiceProvider for ShortStreams {
    fn register(&self, app: &mut Registrar) {
        app.instance(NoticeHub::new(HubLimits {
            per_admin: 2,
            total: 3,
            lifetime: Duration::from_millis(2500),
        }));
    }
}

/// Test application of that site.
fn with_short_streams() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(ShortStreams);
        })
        .create()
}

/// Inserts a notice for `admin`.
async fn new_notice(admin: &str) {
    db::query!(
        "INSERT INTO gp247_admin_notice (type, status, admin_id, admin_created, content, created_at)
         VALUES ('Admin', 0, {admin}, '0', 'k', clock_timestamp() AT TIME ZONE 'UTC')"
    )
    .insert()
    .await
    .expect("insert a notice");
}

/// The open streams.
async fn hub() -> laravel::container::Inject<NoticeHub> {
    laravel::resolve::<NoticeHub>().await.expect("hub")
}

/// A new notice reaches the stream of its administrator, once however often the server looks, and no other stream.
#[laravel::test(app = with_short_streams)]
async fn a_new_notice_reaches_its_administrator_only(app: Application) {
    let owner = administrator("owner").await;
    let partner = administrator("partner").await;
    let news = async {
        while hub().await.open() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        app.tick(NOTICE_TICK).await.expect("look");
        new_notice("AU-owner").await;
        for _ in 0..3 {
            app.tick(NOTICE_TICK).await.expect("look");
        }
    };
    let (heard, silent, ()) = tokio::join!(
        async { app.get(STREAM).acting_as(&owner).await },
        async { app.get(STREAM).acting_as(&partner).await },
        news
    );
    heard.assert_ok().assert_header("content-type", "text/event-stream");
    let names = |body: String| -> Vec<String> {
        body.lines()
            .filter_map(|line| line.strip_prefix("event: "))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(names(heard.text()), ["ready", "changed", "renew"]);
    assert_eq!(names(silent.text()), ["ready", "renew"]);
    assert_eq!(hub().await.open(), 0, "a stream that ended makes room");
}

/// A session that ended while the page was open: the browser's request for a stream is refused, and is not taken for the
/// page to open after signing in.
#[laravel::test(app = with_short_streams)]
async fn a_stream_is_never_the_page_to_come_back_to(app: Application) {
    administrator("owner").await;
    let refused = app.get(STREAM).header("accept", "text/event-stream").await;
    refused
        .assert_unauthorized()
        .assert_session_missing("url.intended")
        .assert_session_missing("_previous.url");
}

/// A guest gets no stream, and a locked account is signed out instead.
#[laravel::test(app = with_short_streams)]
async fn nobody_without_an_active_account_gets_a_stream(app: Application) {
    let owner = administrator("owner").await;
    app.get(STREAM).await.assert_redirect();
    db::query!("UPDATE gp247_admin_user SET status = 0 WHERE id = 'AU-owner'")
        .update()
        .await
        .expect("lock the account");
    let locked = AdminUser { status: 0, ..owner };
    app.get(STREAM)
        .acting_as(&locked)
        .await
        .assert_redirect()
        .assert_guest();
}

/// An administrator, and the server as a whole, get no more than their share of streams.
#[laravel::test(app = with_short_streams)]
async fn streams_are_refused_beyond_the_limits(app: Application) {
    let owner = administrator("owner").await;
    let partner = administrator("partner").await;
    let hub = hub().await;
    let own = (hub.listen("AU-owner"), hub.listen("AU-owner"));
    assert!(own.0.is_some() && own.1.is_some());
    app.get(STREAM).acting_as(&owner).await.assert_status(429);
    let other = hub.listen("AU-other");
    assert!(other.is_some());
    app.get(STREAM).acting_as(&partner).await.assert_status(429);
    drop(own);
    app.get(STREAM).acting_as(&partner).await.assert_ok();
}

/// The database is asked only while somebody looks, and one that does not answer is no trouble.
#[laravel::test(app = support::create)]
async fn the_database_is_asked_only_while_somebody_looks(_app: Application) {
    administrator("owner").await;
    let hub = hub().await;
    assert!(!hub.look().await);
    let listening = hub.listen("AU-owner").expect("a stream");
    assert!(hub.look().await);
    db::query!("ALTER TABLE gp247_admin_notice RENAME TO gp247_admin_notice_gone")
        .update()
        .await
        .expect("move the table away");
    // WHY undone: a failed query ends the transaction it ran in, so the test runs it in one of its own.
    let undone: laravel::Result<()> = db::transaction(async |_| {
        assert!(hub.look().await);
        Err(laravel::Error::msg("undo"))
    })
    .await;
    assert!(undone.is_err());
    db::query!("ALTER TABLE gp247_admin_notice_gone RENAME TO gp247_admin_notice")
        .update()
        .await
        .expect("bring the table back");
    assert!(hub.look().await);
    let told = tokio::time::timeout(Duration::from_secs(1), listening.changed()).await;
    assert!(told.is_ok(), "the page reads what it may have missed");
    drop(listening);
    assert!(!hub.look().await);
}
