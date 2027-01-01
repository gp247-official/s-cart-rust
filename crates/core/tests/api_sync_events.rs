//! Feature-Test: an outside system follows what happens in the shop through the event log, sees only what its account may see,
//! and is told when it fell too far behind.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-event-record
// @aidlc-story US-api-sync-event-read
// @aidlc-story US-api-sync-event-retention
// @aidlc-story US-RBAC-api-route-permission

#[path = "support/api.rs"]
mod api;
mod support;
#[path = "support/sync.rs"]
mod sync;

use api::{assert_refused, body, core, open_admin_api, token};
use gp247_core::api_sync::application::retention::{EventLogCheck, prune, pruned_upto};
use gp247_core::api_sync::infrastructure::provider::clean;
use gp247_core::compat_foundation::application::change_origin::{ChangeOrigin, Source};
use gp247_core::compat_foundation::infrastructure::api::route_check::unguarded_api_routes;
use gp247_core::system_cli::HealthCheck;
use gp247_core::system_cli::domain::health::HealthLevel;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sync::{MOVED, SENT, create, happen, last_id, log_on};

/// The log on, and the token of an administrator who may open every screen.
async fn ready(app: &Application) -> String {
    let amy = support::staff("amy").await;
    support::grant_role(&amy, "administrator").await;
    open_admin_api().await;
    log_on().await;
    token(app, "amy").await
}

/// The log as the bearer of `token` reads it with `query`, once the events of now have settled.
async fn read(app: &Application, token: &str, query: &str) -> Value {
    app.travel(6.seconds());
    let answer = app.get(core(&format!("/events{query}"))).token(token).await;
    answer.assert_ok();
    body(&answer)
}

/// Subjects of a page.
fn subjects(page: &Value) -> Vec<&str> {
    let rows = page["data"].as_array().expect("a page");
    rows.iter()
        .map(|event| event["subject_id"].as_str().expect("subject"))
        .collect()
}

/// An event says what happened, to what, when, where it came from — and nothing its kind does not allow.
#[laravel::test(app = create)]
async fn an_event_tells_what_happened_and_no_more(app: Application) {
    let amy = ready(&app).await;
    ChangeOrigin::begin(Source::Api);
    ChangeOrigin::made_by("admin", "AU-amy");
    let id = happen(SENT, "P-1").await;
    let page = read(&app, &amy, "").await;
    let event = &page["data"][0];
    assert_eq!(
        (&event["id"], &event["type"], &event["subject_id"], &event["store_id"]),
        (&json!(id), &json!(SENT), &json!("P-1"), &json!("1"))
    );
    assert_eq!(event["data"], json!({ "weight": 3 }));
    assert_eq!(event["source"], "api");
    assert_eq!(event["actor"], json!({ "type": "admin", "id": "AU-amy" }));
    let at = event["occurred_at"].as_str().expect("a time");
    assert!(at.len() == 25 && at.ends_with("+00:00"), "{at}");
    assert_eq!(
        page["meta"],
        json!({ "per_page": 100, "next_after": id, "has_more": false })
    );
}

/// Work no request asked for comes from the system.
#[laravel::test(app = create)]
async fn work_nobody_asked_for_comes_from_the_system(app: Application) {
    let amy = ready(&app).await;
    happen(SENT, "P-1").await;
    let page = read(&app, &amy, "").await;
    assert_eq!(
        (&page["data"][0]["source"], &page["data"][0]["actor"]),
        (&json!("system"), &Value::Null)
    );
}

/// Reading on from the last event handled gives every event once, in order.
#[laravel::test(app = create)]
async fn a_reader_goes_on_where_it_stopped(app: Application) {
    let amy = ready(&app).await;
    for subject in ["P-1", "P-2", "P-3"] {
        happen(SENT, subject).await;
    }
    let first = read(&app, &amy, "?page[size]=2").await;
    assert_eq!(subjects(&first), ["P-1", "P-2"]);
    assert_eq!(first["meta"]["has_more"], true);
    let after = &first["meta"]["next_after"];
    let second = read(&app, &amy, &format!("?page[size]=2&after={after}")).await;
    assert_eq!(subjects(&second), ["P-3"]);
    let end = second["meta"]["next_after"].clone();
    let nothing = read(&app, &amy, &format!("?after={end}")).await;
    assert_eq!((&nothing["data"], &nothing["meta"]["next_after"]), (&json!([]), &end));
}

/// A reader of kinds that hardly ever happen moves on with the log, so cleaning what it may not see costs it nothing.
#[laravel::test(app = create)]
async fn a_reader_of_rare_events_keeps_up(app: Application) {
    ready(&app).await;
    let bob = support::staff("bob").await;
    support::grant_permission(&bob, "parcels", "GET::gp247_admin/parcels").await;
    let last = happen(MOVED, "S-1").await;
    let bob = token(&app, "bob").await;
    let quiet = read(&app, &bob, "").await;
    assert_eq!(
        (&quiet["data"], &quiet["meta"]["next_after"]),
        (&json!([]), &json!(last))
    );
    app.travel(31.days());
    assert_eq!(prune().await.expect("prune"), 1);
    let bob = token(&app, "bob").await;
    let on = read(&app, &bob, &format!("?after={last}")).await;
    assert_eq!(on["meta"]["next_after"], json!(last));
    let first = read(&app, &bob, "").await;
    assert_eq!(
        first["meta"]["next_after"],
        json!(last),
        "an empty log still tells where it ends"
    );
    let sent = happen(SENT, "P-1").await;
    let news = read(&app, &bob, &format!("?after={last}")).await;
    assert_eq!(
        (subjects(&news), &news["meta"]["next_after"]),
        (vec!["P-1"], &json!(sent))
    );
}

/// An event written late under an earlier number is not passed over: the page ends before it until it settled.
#[laravel::test(app = create)]
async fn an_event_still_held_back_is_not_passed_over(app: Application) {
    let amy = ready(&app).await;
    app.freeze_second();
    let late = happen(SENT, "late").await;
    let early = happen(SENT, "early").await;
    db::query!("UPDATE gp247_api_event SET occurred_at = occurred_at - interval '3 seconds' WHERE id = {early}")
        .update()
        .await
        .expect("written first");
    app.travel(3.seconds());
    let page = body(&app.get(core("/events")).token(&amy).await);
    assert_eq!(
        (&page["data"], &page["meta"]["next_after"]),
        (&json!([]), &json!(late - 1))
    );
    app.travel(2.seconds());
    assert_eq!(
        subjects(&body(&app.get(core("/events")).token(&amy).await)),
        ["late", "early"]
    );
}

/// An event just written waits a moment: an earlier one may still be on its way.
#[laravel::test(app = create)]
async fn an_event_is_read_once_it_settled(app: Application) {
    let amy = ready(&app).await;
    app.freeze_second();
    happen(SENT, "P-1").await;
    app.travel(4.seconds());
    let early = app.get(core("/events")).token(&amy).await;
    assert_eq!(body(&early)["data"], json!([]));
    app.travel(1.seconds());
    let settled = app.get(core("/events")).token(&amy).await;
    assert_eq!(subjects(&body(&settled)), ["P-1"]);
}

/// Recording that fails is reported and never fails the work it tells about.
#[laravel::test(app = create)]
async fn a_broken_log_stops_nobody(app: Application) {
    let amy = ready(&app).await;
    db::query!("ALTER TABLE gp247_api_event ALTER COLUMN subject_id TYPE varchar(3)")
        .update()
        .await
        .expect("break the table");
    assert_eq!(happen(SENT, "too long").await, 0);
    happen(SENT, "P-1").await;
    assert_eq!(subjects(&read(&app, &amy, "").await), ["P-1"]);
}

/// While the log is off nothing can be read, and the reader is told why.
#[laravel::test(app = create)]
async fn a_log_that_is_off_says_so(app: Application) {
    let amy = support::staff("amy").await;
    support::grant_role(&amy, "administrator").await;
    open_admin_api().await;
    let amy = token(&app, "amy").await;
    let answer = app.get(core("/events")).token(&amy).await;
    assert_refused(&answer, 409, "event_log_disabled");
}

/// An account reads the kinds whose screen it may open; with none of them the log is closed to it.
#[laravel::test(app = create)]
async fn an_account_reads_the_events_of_its_screens(app: Application) {
    ready(&app).await;
    let (bob, eve) = (support::staff("bob").await, support::staff("eve").await);
    support::grant_permission(&bob, "parcels", "GET::gp247_admin/parcels").await;
    support::grant_permission(&eve, "media", "GET::gp247_admin/media").await;
    happen(SENT, "P-1").await;
    happen(MOVED, "S-1").await;
    let bob = token(&app, "bob").await;
    assert_eq!(subjects(&read(&app, &bob, "").await), ["P-1"]);
    let other = read(&app, &bob, &format!("?filter[type]={MOVED}")).await;
    assert_eq!(other["data"], json!([]));
    let eve = token(&app, "eve").await;
    let answer = app.get(core("/events")).token(&eve).await;
    assert_refused(&answer, 403, "forbidden");
    let nobody = app.get(core("/events")).await;
    assert_refused(&nobody, 401, "unauthenticated");
}

/// A reader picks the kinds it wants; what it cannot mean is refused.
#[laravel::test(app = create)]
async fn a_reader_picks_kinds(app: Application) {
    let amy = ready(&app).await;
    happen(SENT, "P-1").await;
    happen(MOVED, "S-1").await;
    let one = read(&app, &amy, &format!("?filter[type]={MOVED},no.such")).await;
    assert_eq!(subjects(&one), ["S-1"]);
    for query in ["?after=x", "?filter=parcel.sent", "?page[size]=x"] {
        let answer = app.get(core(&format!("/events{query}"))).token(&amy).await;
        assert_refused(&answer, 422, "validation_failed");
    }
}

/// Events past the days they are kept are removed; whoever had not read them is told to start over.
#[laravel::test(app = create)]
async fn a_reader_who_fell_behind_is_told(app: Application) {
    ready(&app).await;
    let old = happen(SENT, "P-1").await;
    happen(SENT, "P-2").await;
    app.travel(29.days());
    assert_eq!(prune().await.expect("prune"), 0);
    let kept = happen(SENT, "P-3").await;
    app.travel(2.days());
    let day = EventLogCheck.run().await.expect("check");
    assert_eq!(day.level, HealthLevel::Ok, "a day late is no reason to worry");
    clean().await;
    assert_eq!(pruned_upto().await.expect("mark"), kept - 1);
    assert_eq!(prune().await.expect("again"), 0);

    let amy = token(&app, "amy").await;
    let answer = app.get(core(&format!("/events?after={old}"))).token(&amy).await;
    assert_refused(&answer, 410, "cursor_expired");
    let next = kept - 1;
    assert_eq!(subjects(&read(&app, &amy, &format!("?after={next}")).await), ["P-3"]);
    assert_eq!(subjects(&read(&app, &amy, "").await), ["P-3"]);
}

/// A log nobody cleans is reported.
#[laravel::test(app = create)]
async fn a_log_that_is_not_cleaned_is_reported(app: Application) {
    log_on().await;
    happen(SENT, "P-1").await;
    app.travel(33.days());
    let found = EventLogCheck.run().await.expect("check");
    assert_eq!(found.level, HealthLevel::Warning);
}

/// More events than one statement removes are all removed.
#[laravel::test(app = create)]
async fn a_long_log_is_cleaned_whole(app: Application) {
    log_on().await;
    db::query!(
        "INSERT INTO gp247_api_event (type, subject_id, source, data, occurred_at)
         SELECT 'parcel.sent', n::text, 'system', '{{}}', '2020-01-01' FROM generate_series(1, 2100) n"
    )
    .insert()
    .await
    .expect("fill the log");
    let last = last_id().await;
    assert_eq!(prune().await.expect("prune"), 2100);
    assert_eq!(pruned_upto().await.expect("mark"), last);
    drop(app);
}

/// The log is behind the same gates as every other route of the administrators.
#[laravel::test(app = create)]
async fn the_log_is_behind_the_gates(app: Application) {
    let routes = app.routes();
    assert_eq!(unguarded_api_routes(routes), Vec::<String>::new());
}
