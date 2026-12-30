//! Feature-Test: whatever an administrator changes leaves one row in the operation log telling how it ended, reading
//! leaves none, and the log never gets in the way of the change itself.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-livewire-operation-log
// @aidlc-story US-rbac-handler-authorization
// @aidlc-adr ADR-admin-shell-operation-log-middleware

mod support;

use gp247_core::admin_shell::{admin_slots, mount_admin};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use serde_json::json;
use support::operations::{LOG, administrator, break_table, only_row, rows};

const CUSTOM: &str = "/gp247_admin/config/custom";
const SERVER_INFO: &str = "/gp247_admin/server_info";
const BROWSER: &str = "Test Browser 1.0";

/// A crate with writes of its own.
struct WorkshopProvider;

impl ServiceProvider for WorkshopProvider {
    /// Declares the paths of the crate.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config).routes(["workshop/*"]);
    }

    /// Mounts writes that end in different ways, without a word about the log.
    fn register(&self, app: &mut Registrar) {
        mount_admin(
            app,
            true,
            |_| {},
            |route| {
                route.post("/workshop/tool", async || "stored");
                route.delete("/workshop/tool", async || "removed");
                route.post("/workshop/broken", async || laravel::abort(500));
                route.post("/workshop/closed", async || laravel::abort(403));
                route.post("/workshop/slow", async || {
                    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                    "late"
                });
                route.get("/workshop/tool", async || "tool");
            },
        );
    }
}

/// Test application with the workshop crate.
fn with_workshop() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(WorkshopProvider);
        })
        .create()
}

/// Test application of a site that records nothing.
fn without_log() -> Application {
    support::configure().with_env("GP247_ADMIN_LOG", "false").create()
}

/// A saved form leaves who, what, from where and what was submitted.
#[laravel::test(app = support::create)]
async fn a_saved_form_leaves_one_row_telling_who_what_and_from_where(app: Application) {
    let admin = administrator("owner").await;
    app.post(CUSTOM)
        .acting_as(&admin)
        .with_ip([198, 51, 100, 7])
        .header("user-agent", BROWSER)
        .json(json!({ "key": "greeting", "value": "Hello", "detail": " Shown at the top " }))
        .await
        .assert_redirect();
    let row = only_row().await;
    assert_eq!(
        (row.user_id.as_str(), row.method.as_str(), row.path.as_str()),
        ("AU-owner", "POST", CUSTOM)
    );
    assert_eq!(
        (row.ip.as_str(), row.user_agent.as_deref()),
        ("198.51.100.7", Some(BROWSER))
    );
    assert_eq!(
        row.content(),
        json!({ "result": "done", "data": { "key": "greeting", "value": "***", "detail": "Shown at the top" } })
    );
    let age =
        db::query!("SELECT EXTRACT(EPOCH FROM (now() AT TIME ZONE 'UTC') - created_at)::bigint FROM gp247_admin_log")
            .scalar::<i64>()
            .await
            .unwrap()
            .unwrap();
    assert!((-2..60).contains(&age), "written {age} seconds ago in UTC");
}

/// A form posted by a plain page, not by a script, is recorded alike.
#[laravel::test(app = support::create)]
async fn a_form_posted_without_scripts_is_recorded_alike(app: Application) {
    let admin = administrator("owner").await;
    app.post(CUSTOM)
        .acting_as(&admin)
        .form([("key", "greeting"), ("value", "Hello"), ("detail", "Shown")])
        .await
        .assert_redirect();
    assert_eq!(only_row().await.content()["data"]["detail"], "Shown");
}

/// Refused input is recorded as refused.
#[laravel::test(app = support::create)]
async fn a_refused_form_is_recorded_as_invalid(app: Application) {
    let admin = administrator("owner").await;
    app.post(CUSTOM)
        .acting_as(&admin)
        .from(CUSTOM)
        .json(json!({ "key": "not a key!", "value": "x" }))
        .await;
    let row = only_row().await;
    assert_eq!(
        (row.result().as_str(), &row.content()["data"]["key"]),
        ("invalid", &json!("not a key!"))
    );
}

/// The routes of another crate are recorded without that crate asking for it, however they end.
#[laravel::test(app = with_workshop)]
async fn writes_of_every_crate_are_recorded_however_they_end(app: Application) {
    let admin = administrator("owner").await;
    app.post("/gp247_admin/workshop/tool")
        .acting_as(&admin)
        .json(json!({ "name": "saw" }))
        .await
        .assert_ok();
    app.delete("/gp247_admin/workshop/tool")
        .acting_as(&admin)
        .await
        .assert_ok();
    app.post("/gp247_admin/workshop/broken")
        .acting_as(&admin)
        .await
        .assert_status(500);
    app.post("/gp247_admin/workshop/closed")
        .acting_as(&admin)
        .await
        .assert_forbidden();
    let ends: Vec<(String, String)> = rows()
        .await
        .iter()
        .map(|row| (row.method.clone(), row.result()))
        .collect();
    let expected = [
        ("POST", "done"),
        ("DELETE", "done"),
        ("POST", "failed"),
        ("POST", "denied"),
    ];
    assert_eq!(
        ends,
        expected.map(|(method, result)| (method.to_string(), result.to_string()))
    );
}

/// Looking around leaves nothing.
#[laravel::test(app = with_workshop)]
async fn opening_screens_leaves_no_row(app: Application) {
    let admin = administrator("owner").await;
    for path in ["/gp247_admin", SERVER_INFO, LOG, "/gp247_admin/workshop/tool"] {
        app.get(path).acting_as(&admin).await.assert_ok();
    }
    assert!(rows().await.is_empty());
}

/// Whoever tries what they may not leaves one row, for a screen as for a change.
#[laravel::test(app = support::create)]
async fn a_request_without_permission_leaves_one_row_with_the_reason(app: Application) {
    administrator("owner").await;
    let clerk = support::staff("clerk").await;
    app.get(SERVER_INFO)
        .acting_as(&clerk)
        .header("user-agent", BROWSER)
        .await
        .assert_forbidden();
    app.post(CUSTOM)
        .acting_as(&clerk)
        .json(json!({ "key": "a", "value": "b" }))
        .await
        .assert_forbidden();
    let rows = rows().await;
    let seen: Vec<_> = rows
        .iter()
        .map(|row| (row.method.as_str(), row.path.as_str(), row.result()))
        .collect();
    assert_eq!(
        seen,
        [
            ("GET", SERVER_INFO, "denied".to_string()),
            ("POST", CUSTOM, "denied".to_string())
        ]
    );
    assert_eq!(rows[0].content()["reason"], "no_permission");
    assert_eq!(
        (rows[0].user_id.as_str(), rows[0].user_agent.as_deref()),
        ("AU-clerk", Some(BROWSER))
    );
}

/// Someone without the dashboard is led to their own first page: that is no refusal worth a row. A guest has no name.
#[laravel::test(app = support::create)]
async fn being_led_elsewhere_after_sign_in_and_guests_leave_no_row(app: Application) {
    administrator("owner").await;
    let clerk = support::staff("clerk").await;
    app.get("/gp247_admin").acting_as(&clerk).await.assert_redirect();
    app.post(CUSTOM).json(json!({ "key": "a", "value": "b" })).await;
    assert!(rows().await.is_empty());
}

/// A write that is answered with a redirect before its screen ran is not recorded as done.
#[laravel::test(app = support::create)]
async fn a_write_stopped_before_its_screen_is_not_recorded_as_done(app: Application) {
    let mut admin = administrator("owner").await;
    admin.password_change_required = 1;
    let mut other = administrator("other").await;
    other.status = 0;
    for user in [&admin, &other] {
        app.post(CUSTOM)
            .acting_as(user)
            .json(json!({ "key": "greeting", "value": "Hello" }))
            .await
            .assert_redirect();
    }
    let reasons: Vec<_> = rows()
        .await
        .iter()
        .map(|row| (row.result(), row.content()["reason"].clone()))
        .collect();
    let expected = ["password_change_required", "account_locked"];
    assert_eq!(reasons, expected.map(|reason| ("denied".to_string(), json!(reason))));
}

/// A client that leaves before the answer does not escape the log.
#[laravel::test(app = with_workshop)]
async fn a_write_whose_client_left_is_recorded_as_interrupted(app: Application) {
    let admin = administrator("owner").await;
    let request = app
        .post("/gp247_admin/workshop/slow")
        .acting_as(&admin)
        .json(json!({ "name": "saw" }));
    let answer = tokio::time::timeout(std::time::Duration::from_millis(1500), async { request.await }).await;
    assert!(answer.is_err(), "the client left before the answer");
    for _ in 0..50 {
        if !rows().await.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(only_row().await.result(), "interrupted");
}

/// Somebody hammering on a closed door fills no more than its share.
#[laravel::test(app = support::create)]
async fn refusals_of_one_administrator_are_recorded_up_to_a_limit(app: Application) {
    administrator("owner").await;
    let clerk = support::staff("clerk").await;
    app.freeze_time();
    for _ in 0..65 {
        app.get(SERVER_INFO).acting_as(&clerk).await.assert_forbidden();
    }
    assert_eq!(rows().await.len(), 60);
}

/// Signing out names who did.
#[laravel::test(app = support::create)]
async fn signing_out_is_recorded_with_who_signed_out(app: Application) {
    let admin = administrator("owner").await;
    app.post("/gp247_admin/auth/logout")
        .acting_as(&admin)
        .await
        .assert_redirect()
        .assert_guest();
    let row = only_row().await;
    assert_eq!((row.user_id.as_str(), row.result().as_str()), ("AU-owner", "done"));
}

/// When the row cannot be written, the change is still made and answered as usual.
#[laravel::test(app = support::create)]
async fn a_log_that_cannot_be_written_does_not_stop_the_change(app: Application) {
    let admin = administrator("owner").await;
    break_table("gp247_admin_log").await;
    app.post(CUSTOM)
        .acting_as(&admin)
        .json(json!({ "key": "greeting", "value": "Hello" }))
        .await
        .assert_redirect();
    let saved = db::query!("SELECT value FROM gp247_admin_config WHERE key = 'greeting'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(saved.as_deref(), Some("Hello"));
}

/// The owner may switch the log off, refusals included.
#[laravel::test(app = without_log)]
async fn a_site_that_switched_the_log_off_records_nothing(app: Application) {
    let admin = administrator("owner").await;
    let clerk = support::staff("clerk").await;
    app.post(CUSTOM)
        .acting_as(&admin)
        .json(json!({ "key": "a", "value": "b" }))
        .await
        .assert_redirect();
    app.get(SERVER_INFO).acting_as(&clerk).await.assert_forbidden();
    assert!(rows().await.is_empty());
}
