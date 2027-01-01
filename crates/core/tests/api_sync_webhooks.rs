//! Feature-Test: an administrator has events sent to an address of theirs, signed; a receiver that fails is asked again for
//! about fifteen hours, and one that keeps failing is left alone.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-webhook-register
// @aidlc-story US-api-sync-webhook-delivery

mod support;
#[path = "support/sync.rs"]
mod sync;

use gp247_core::admin_shell::AdminUser;
use gp247_core::api_sync::application::delivery::{DeliverWebhook, WebhookQueueCheck, deliver, send_due, signature};
use gp247_core::api_sync::application::retention::prune;
use gp247_core::api_sync::application::webhooks::{WebhookInput, create as register, secret_of};
use gp247_core::api_sync::infrastructure::provider::send;
use gp247_core::system_cli::HealthCheck;
use gp247_core::system_cli::domain::health::HealthLevel;
use laravel::db;
use laravel::http::client::{self, HttpFake, Request};
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sync::{MOVED, SENT, create, happen, log_on};

const SCREEN: &str = "/gp247_admin/api_connection";
const FORMS: &str = "/gp247_admin/api_webhook";
/// A public address written as a number: the tests ask no name server.
const ERP: &str = "https://93.184.216.34/hook";

/// The one number a query finds.
macro_rules! only {
    ($sql:literal) => {
        db::query!($sql).scalar::<i64>().await.expect("read").expect("a number")
    };
}

/// An administrator who may open every screen.
async fn owner() -> AdminUser {
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;
    admin
}

/// Posts `form` to `path` below the webhook forms.
async fn post(app: &Application, admin: &AdminUser, path: &str, form: Value) -> TestResponse {
    app.post(format!("{FORMS}{path}"))
        .from(SCREEN)
        .acting_as(admin)
        .json(form)
        .await
}

/// The form of a webhook for [`SENT`] at `url`.
fn form(url: &str) -> Value {
    json!({ "url": url, "event_types": [SENT], "active": true })
}

/// A webhook for [`SENT`] at [`ERP`]; returns its id and key.
async fn webhook() -> (i64, String) {
    log_on().await;
    let secret = register(&WebhookInput {
        url: ERP.to_owned(),
        event_types: vec![SENT.to_owned()],
        active: true,
    })
    .await
    .expect("register");
    (only!("SELECT MAX(id) FROM gp247_api_webhook"), secret)
}

/// The newest delivery: `(status, attempts, last status code, last error)`.
async fn delivery() -> (String, i16, Option<i16>, Option<String>) {
    db::query!(
        "SELECT status, attempts, last_status_code, last_error FROM gp247_api_webhook_delivery ORDER BY id DESC LIMIT 1"
    )
    .select_as::<(String, i16, Option<i16>, Option<String>)>()
    .await
    .expect("read")
    .into_iter()
    .next()
    .expect("a delivery")
}

/// `(status, consecutive failures, whether a reason is kept)` of webhook `id`.
async fn state(id: i64) -> (i16, i32, bool) {
    db::query!(
        "SELECT status, consecutive_failures, disabled_reason IS NOT NULL FROM gp247_api_webhook WHERE id = {id}"
    )
    .select_as::<(i16, i32, bool)>()
    .await
    .expect("read")
    .into_iter()
    .next()
    .expect("the webhook")
}

/// A receiver that always answers `status`.
fn answering(status: u16) -> HttpFake {
    client::fake().with("93.184.216.34/*", status).prevent_stray_requests()
}

/// Header `name` of `request`.
fn header<'r>(request: &'r Request, name: &str) -> &'r str {
    request.header(name).unwrap_or_default()
}

/// The key is shown once, on the page after; the page, the log and the table never hold it in the clear.
#[laravel::test(app = create)]
async fn a_new_webhook_shows_its_key_once(app: Application) {
    let admin = owner().await;
    let page = app
        .post(FORMS)
        .from(SCREEN)
        .acting_as(&admin)
        .json(form(ERP))
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia();
    let secret = page.page().flash["webhook_secret"].as_str().expect("shown").to_owned();
    assert_eq!(secret.len(), 64);
    page.equals("webhooks.items.0.url", ERP)
        .equals("webhooks.items.0.event_types.0", SENT)
        .equals("webhooks.items.0.active", true)
        .equals("webhooks.types.0", SENT)
        .equals("webhooks.types.1", MOVED);
    let id = only!("SELECT id FROM gp247_api_webhook");
    assert_eq!(secret_of(id).await.expect("read"), secret);
    let again = app.get(SCREEN).acting_as(&admin).await;
    assert!(!again.text().contains(&secret));
    let stored = db::query!(
        "SELECT (SELECT string_agg(COALESCE(value, ''), ' ') FROM gp247_admin_config) || (SELECT string_agg(secret, ' ') FROM gp247_api_webhook)
                || COALESCE((SELECT string_agg(input, ' ') FROM gp247_admin_log), '')"
    )
    .scalar::<String>()
    .await
    .expect("read")
    .expect("text");
    assert!(!stored.contains(&secret));
}

/// Only an address outside, over https, is taken; and at least one kind that exists.
#[laravel::test(app = create)]
async fn a_bad_webhook_is_refused(app: Application) {
    let admin = owner().await;
    for url in [
        "http://93.184.216.34/hook",
        "https://127.0.0.1/hook",
        "https://10.1.2.3/hook",
        "https://169.254.169.254/latest",
        "https://localhost/hook",
        "https://user:pass@93.184.216.34/",
        "",
    ] {
        post(&app, &admin, "", form(url)).await.assert_invalid(&["url"]);
    }
    for kinds in [json!([]), json!(["no.such"]), json!([SENT, "no.such"])] {
        let refused = post(
            &app,
            &admin,
            "",
            json!({ "url": ERP, "event_types": kinds, "active": true }),
        )
        .await;
        refused.assert_invalid(&["event_types"]);
    }
    assert_eq!(only!("SELECT COUNT(*) FROM gp247_api_webhook"), 0);
}

/// Somebody who may use the API screen but is no administrator neither sees nor changes webhooks.
#[laravel::test(app = create)]
async fn webhooks_are_for_administrators(app: Application) {
    let (id, _) = webhook().await;
    let bob = support::staff("bob").await;
    support::grant_permission(
        &bob,
        "api",
        "ANY::gp247_admin/api_connection*,ANY::gp247_admin/api_webhook*",
    )
    .await;
    let page = app.get(SCREEN).acting_as(&bob).await;
    page.assert_ok().assert_inertia().equals("webhooks", Value::Null);
    assert!(!page.text().contains(ERP));
    for path in [
        String::new(),
        format!("/{id}"),
        format!("/{id}/secret"),
        format!("/{id}/delete"),
    ] {
        let answer = post(&app, &bob, &path, form(ERP)).await;
        assert!(
            answer.status() == 403 || answer.status().is_redirection(),
            "{path}: {}",
            answer.status()
        );
    }
    assert_eq!(only!("SELECT COUNT(*) FROM gp247_api_webhook"), 1);
}

/// An event of a chosen kind is sent at once, as the log tells it, signed with the key.
#[laravel::test(app = create)]
async fn an_event_is_sent_signed(_app: Application) {
    let (_, secret) = webhook().await;
    let http = answering(204);
    let id = happen(SENT, "P-1").await;
    happen(MOVED, "S-1").await;
    http.assert_sent_count(1);
    let request = http.sent().into_iter().next().expect("sent");
    let body = std::str::from_utf8(request.body()).expect("text").to_owned();
    let told: Value = serde_json::from_str(&body).expect("json");
    assert_eq!(
        (&told["id"], &told["type"], &told["data"]),
        (&json!(id), &json!(SENT), &json!({ "weight": 3 }))
    );
    assert_eq!(header(&request, "X-GP247-Event-Id"), id.to_string());
    assert_eq!(header(&request, "X-GP247-Event-Type"), SENT);
    assert_eq!(header(&request, "User-Agent"), "GP247-Webhook/1.0");
    let signed = header(&request, "X-GP247-Signature");
    let at: i64 = signed
        .strip_prefix("t=")
        .and_then(|rest| rest.split_once(','))
        .and_then(|(at, _)| at.parse().ok())
        .expect("a time");
    assert_eq!(signed, signature(&secret, at, &body));
    assert_eq!(delivery().await, ("delivered".into(), 1, Some(204), None));
}

/// A failed delivery is tried again after longer and longer waits, and given up after the sixth try.
#[laravel::test(app = create)]
async fn a_failed_delivery_is_tried_again_and_given_up(app: Application) {
    webhook().await;
    let http = answering(500);
    app.freeze_second();
    happen(SENT, "P-1").await;
    assert_eq!(
        delivery().await,
        ("pending".into(), 1, Some(500), Some("http_500".into()))
    );
    let mut tries = 1;
    for minutes in [1_i64, 5, 30, 120, 720] {
        app.travel((minutes * 60 - 1).seconds());
        send().await;
        http.assert_sent_count(tries);
        app.travel(1.seconds());
        send().await;
        tries += 1;
        http.assert_sent_count(tries);
    }
    assert_eq!(
        delivery().await,
        ("failed".into(), 6, Some(500), Some("http_500".into()))
    );
    app.travel(2.days());
    send().await;
    http.assert_sent_count(6);
}

/// A receiver that sends the event elsewhere, or does not answer, did not take it.
#[laravel::test(app = create)]
async fn only_a_success_counts(_app: Application) {
    webhook().await;
    let http = client::fake().with(
        "93.184.216.34/*",
        client::sequence().push(302).push(client::failed_connection()),
    );
    happen(SENT, "P-1").await;
    assert_eq!(
        delivery().await,
        ("pending".into(), 1, Some(302), Some("http_302".into()))
    );
    happen(SENT, "P-2").await;
    assert_eq!(delivery().await, ("pending".into(), 1, None, Some("no_answer".into())));
    http.assert_sent_count(2);
}

/// After fifty failures in a row a webhook is switched off; turned on again it starts afresh and gets what it is owed.
#[laravel::test(app = create)]
async fn a_webhook_that_keeps_failing_is_switched_off(app: Application) {
    let admin = owner().await;
    let (id, _) = webhook().await;
    db::query!("UPDATE gp247_api_webhook SET consecutive_failures = 48 WHERE id = {id}")
        .update()
        .await
        .expect("almost there");
    let http = answering(500);
    happen(SENT, "P-1").await;
    assert_eq!(state(id).await, (1, 49, false));
    happen(SENT, "P-2").await;
    assert_eq!(state(id).await, (0, 50, true));
    happen(SENT, "P-3").await;
    app.travel(1.hours());
    send().await;
    http.assert_sent_count(2);
    let page = app.get(SCREEN).acting_as(&admin).await;
    page.assert_ok()
        .assert_inertia()
        .equals("webhooks.items.0.auto_disabled", true)
        .equals("webhooks.items.0.deliveries.0.last_error", "http_500")
        .equals("webhooks.items.0.deliveries.0.kind", SENT);
    drop(http);

    let http = answering(200);
    post(&app, &admin, &format!("/{id}"), form(ERP)).await.assert_redirect();
    assert_eq!(state(id).await, (1, 0, false));
    http.assert_sent_count(2);
}

/// A success ends the count of failures.
#[laravel::test(app = create)]
async fn a_success_ends_the_count(_app: Application) {
    let (id, _) = webhook().await;
    db::query!("UPDATE gp247_api_webhook SET consecutive_failures = 9 WHERE id = {id}")
        .update()
        .await
        .expect("failures");
    let _http = answering(200);
    happen(SENT, "P-1").await;
    assert_eq!(state(id).await, (1, 0, false));
}

/// A delivery is sent by whoever claims it: sending it again finds nothing to do.
#[laravel::test(app = create)]
async fn a_delivery_is_not_sent_twice(app: Application) {
    webhook().await;
    let http = answering(500);
    app.freeze_second();
    happen(SENT, "P-1").await;
    let id = only!("SELECT MAX(id) FROM gp247_api_webhook_delivery");
    deliver(id).await.expect("not due");
    assert_eq!(send_due().await.expect("nothing due"), 0);
    http.assert_sent_count(1);
    deliver(id + 1).await.expect("unknown");
}

/// A last try whose worker died is given up, and an event cleaned before it was sent blames nobody.
#[laravel::test(app = create)]
async fn what_cannot_be_sent_any_more_is_given_up(app: Application) {
    let (id, _) = webhook().await;
    let _http = answering(500);
    happen(SENT, "P-1").await;
    db::query!("UPDATE gp247_api_webhook_delivery SET attempts = 6, last_error = NULL")
        .update()
        .await
        .expect("died");
    app.travel(1.hours());
    send().await;
    assert_eq!(
        delivery().await,
        ("failed".into(), 6, Some(500), Some("no_answer".into()))
    );

    happen(SENT, "P-2").await;
    let failures = state(id).await.1;
    db::query!("DELETE FROM gp247_api_event")
        .delete()
        .await
        .expect("cleaned");
    app.travel(1.hours());
    send().await;
    assert_eq!(delivery().await.3.as_deref(), Some("gone"));
    assert_eq!(state(id).await.1, failures);
}

/// The address may hold the password of the receiver: the operation log says that it was sent, not what it was.
#[laravel::test(app = create)]
async fn the_address_is_not_in_the_operation_log(app: Application) {
    let admin = owner().await;
    post(&app, &admin, "", form("https://93.184.216.34/T0/s3cret"))
        .await
        .assert_redirect();
    let logged = db::query!("SELECT string_agg(input, ' ') FROM gp247_admin_log WHERE path LIKE '%api_webhook%'")
        .scalar::<String>()
        .await
        .expect("read")
        .expect("a line");
    assert!(logged.contains("event_types") && !logged.contains("s3cret"), "{logged}");
}

/// What waits for a webhook that stays off goes with the days the log is kept.
#[laravel::test(app = create)]
async fn what_a_webhook_never_took_is_forgotten(app: Application) {
    let (id, _) = webhook().await;
    let _http = answering(500);
    happen(SENT, "P-1").await;
    db::query!("UPDATE gp247_api_webhook SET status = 0 WHERE id = {id}")
        .update()
        .await
        .expect("switch off");
    app.travel(29.days());
    prune().await.expect("prune");
    assert_eq!(db::table("gp247_api_webhook_delivery").count().await.expect("count"), 1);
    app.travel(2.days());
    prune().await.expect("prune");
    assert_eq!(db::table("gp247_api_webhook_delivery").count().await.expect("count"), 0);
}

/// Deliveries nobody sends are reported.
#[laravel::test(app = create)]
async fn a_queue_nobody_works_on_is_reported(app: Application) {
    webhook().await;
    let _http = answering(500);
    app.freeze_second();
    happen(SENT, "P-1").await;
    app.travel(10.minutes());
    assert_eq!(WebhookQueueCheck.run().await.expect("check").level, HealthLevel::Ok);
    app.travel(10.minutes());
    assert_eq!(
        WebhookQueueCheck.run().await.expect("check").level,
        HealthLevel::Warning
    );
}

/// Messages wait in a queue of their own, behind the mails of the shop.
#[laravel::test(app = create)]
async fn a_message_waits_in_a_queue_of_its_own(_app: Application) {
    webhook().await;
    let queue = queue::fake();
    happen(SENT, "P-1").await;
    let pushed = queue.pushed::<DeliverWebhook>();
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0].queue(), "webhooks");
}

/// A new key signs from the next message on; a removed webhook leaves nothing behind.
#[laravel::test(app = create)]
async fn a_key_is_replaced_and_a_webhook_removed(app: Application) {
    let admin = owner().await;
    let (id, old) = webhook().await;
    let http = answering(500);
    post(&app, &admin, &format!("/{id}/secret"), json!({}))
        .await
        .assert_redirect();
    let new = secret_of(id).await.expect("read");
    assert_ne!(new, old);
    happen(SENT, "P-1").await;
    let request = http.sent().into_iter().next().expect("sent");
    let body = std::str::from_utf8(request.body()).expect("text").to_owned();
    let signed = header(&request, "X-GP247-Signature").to_owned();
    let at: i64 = signed[2..]
        .split(',')
        .next()
        .and_then(|at| at.parse().ok())
        .expect("a time");
    assert_eq!(signed, signature(&new, at, &body));

    post(&app, &admin, &format!("/{id}/delete"), json!({}))
        .await
        .assert_redirect();
    for table in ["gp247_api_webhook", "gp247_api_webhook_delivery"] {
        assert_eq!(db::table(table).count().await.expect("count"), 0, "{table}");
    }
    assert_eq!(
        only!("SELECT COUNT(*) FROM gp247_admin_config WHERE code = 'api_webhook'"),
        0
    );
    for path in ["", "/secret", "/delete"] {
        post(&app, &admin, &format!("/{id}{path}"), form(ERP))
            .await
            .assert_not_found();
    }
}
