//! Feature-Test: through the API an administrator does what their role lets them do on the admin screens, no more and no less,
//! and every request leaves a line in the operation log.
// @aidlc-unit compat-foundation
// @aidlc-story US-RBAC-api-route-permission
// @aidlc-story US-CMP-api-admin-access-log
// @aidlc-story US-CMP-api-admin-store-scope
// @aidlc-story US-CMP-api-package-route-registration
// @aidlc-adr ADR-compat-foundation-api-route-seam

#[path = "support/api.rs"]
mod api;
mod support;

use std::sync::Arc;

use api::{assert_refused, core, open_admin_api, sign_in, text, token};
use gp247_core::admin_shell::AdminUser;
use gp247_core::admin_shell::admin_slots;
use gp247_core::admin_shell::domain::route_rule::RouteRule;
use gp247_core::admin_shell::infrastructure::middleware::AdminStore;
use gp247_core::compat_foundation::infrastructure::api::mount_api;
use gp247_core::compat_foundation::infrastructure::api::route_check::unguarded_api_routes;
use gp247_core::rbac::application::fence::{ActionFence, FenceFuture, action_fences};
use gp247_core::rbac::domain::api_access::ApiRouteAccess;
use gp247_core::rbac::domain::decision::AccessRequest;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;

/// A crate with a Reports screen, its API, and a route nobody declared a screen for.
struct Reports;

impl ServiceProvider for Reports {
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config).route(RouteRule::new("reports"));
    }

    fn register(&self, app: &mut Registrar) {
        mount_api(app, |api| {
            api.admin(ApiRouteAccess::read("reports"), |route| {
                route.get("/report/list", async |store: AdminStore| store.store().to_string());
                route.post("/report/mislabelled", async || "written");
            });
            api.admin(ApiRouteAccess::write("reports"), |route| {
                route.post("/report/{id}/note", async || "noted");
            });
            api.admin(ApiRouteAccess::read("forgotten"), |route| {
                route.get("/forgotten", async || "never served");
            });
        });
    }
}

/// A rule of a plugin that keeps `kim` out and breaks for `max`.
struct Fence;

impl ActionFence for Fence {
    fn veto<'a>(&'a self, admin: &'a AdminUser, _request: &'a AccessRequest<'a>) -> FenceFuture<'a> {
        Box::pin(async move {
            match admin.username.as_str() {
                "kim" => Ok(Some("not_your_store".to_owned())),
                "max" => Err(laravel::Error::msg("the rule broke")),
                _ => Ok(None),
            }
        })
    }
}

/// A plugin with [`Fence`].
struct FencePlugin;

impl ServiceProvider for FencePlugin {
    fn config(&self, config: &mut Config, _env: &Env) {
        action_fences(config).push(Arc::new(Fence));
    }
}

fn with_reports() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(Reports);
        })
        .create()
}

fn with_fence() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(Reports).add(FencePlugin);
        })
        .create()
}

/// A route mounted past [`mount_api`].
fn with_a_hole() -> Application {
    support::configure()
        .with_routing(|routing, _| {
            routing.api(|route: &mut laravel::routing::Router| {
                route.get("/v2/core/secrets", async || "open");
            });
        })
        .create()
}

/// Reads the report list with `token`.
async fn read(app: &Application, token: &str) -> TestResponse {
    app.get(core("/report/list?page=2"))
        .header("authorization", format!("Bearer {token}"))
        .await
}

/// Writes a note with `token`.
async fn write(app: &Application, token: &str) -> TestResponse {
    app.post(core("/report/7/note"))
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "text": "late", "password": "hunter2" }))
        .await
}

/// Reading needs the right to open the screen, writing the right to change something on it.
#[laravel::test(app = with_reports)]
async fn an_administrator_may_do_what_the_screen_lets_them(app: Application) {
    open_admin_api().await;
    for (name, role) in [("owner", "administrator"), ("viewer", "view.all")] {
        support::grant_role(&support::staff(name).await, role).await;
    }
    support::grant_permission(&support::staff("reader").await, "r", "GET::gp247_admin/reports").await;
    support::grant_permission(&support::staff("writer").await, "w", "ANY::gp247_admin/reports").await;
    support::staff("nobody").await;
    for (name, may_read, may_write) in [
        ("owner", true, true),
        ("viewer", true, false),
        ("reader", true, false),
        ("writer", true, true),
        ("nobody", false, false),
    ] {
        let token = token(&app, name).await;
        for (answer, allowed) in [
            (read(&app, &token).await, may_read),
            (write(&app, &token).await, may_write),
        ] {
            if allowed {
                answer.assert_ok();
            } else {
                assert_refused(&answer, 403, "forbidden");
            }
        }
    }
}

/// Taking a role away works from the next request on: the token carries no permission.
#[laravel::test(app = with_reports)]
async fn a_permission_taken_away_ends_at_once(app: Application) {
    open_admin_api().await;
    let owner = support::staff("owner").await;
    support::grant_role(&owner, "administrator").await;
    let token = token(&app, "owner").await;
    let answer = read(&app, &token).await;
    answer.assert_ok();
    assert_eq!(answer.text(), "1", "the root store");
    let id = owner.id.as_str();
    db::query!("DELETE FROM gp247_admin_role_user WHERE user_id = {id}")
        .delete()
        .await
        .expect("take the role");
    let grants = laravel::resolve::<gp247_core::rbac::application::snapshot::RbacStore>()
        .await
        .expect("the grants");
    grants.invalidate().await.expect("tell");
    assert_refused(&read(&app, &token).await, 403, "forbidden");
}

/// A route for a screen no crate declared is refused to everybody, administrators included.
#[laravel::test(app = with_reports)]
async fn a_route_for_an_unknown_screen_serves_nobody(app: Application) {
    open_admin_api().await;
    support::grant_role(&support::staff("owner").await, "administrator").await;
    let token = token(&app, "owner").await;
    let answer = app
        .get(core("/forgotten"))
        .header("authorization", format!("Bearer {token}"))
        .await;
    assert_refused(&answer, 403, "forbidden");
    assert_refused(&app.get(core("/report/list")).await, 401, "unauthenticated");
}

/// The rules plugins put in front of the screens stand in front of the API as well; a broken one refuses.
#[laravel::test(app = with_fence)]
async fn the_rules_of_plugins_hold_for_the_api(app: Application) {
    open_admin_api().await;
    for (name, allowed) in [("owner", true), ("kim", false), ("max", false)] {
        support::grant_role(&support::staff(name).await, "administrator").await;
        let answer = read(&app, &token(&app, name).await).await;
        if allowed {
            answer.assert_ok();
        } else {
            assert_refused(&answer, 403, "forbidden");
        }
    }
}

/// Somebody who must choose a new password gets no token, and an older token only signs them out.
#[laravel::test(app = with_reports)]
async fn a_password_that_must_be_changed_opens_nothing(app: Application) {
    open_admin_api().await;
    let owner = support::staff("owner").await;
    support::grant_role(&owner, "administrator").await;
    let token = token(&app, "owner").await;
    let renewable = text(
        &sign_in(&app, "owner", json!({ "with_refresh": true })).await,
        "refresh_token",
    );
    let renew = async || {
        app.post(core("/refresh"))
            .json(json!({ "refresh_token": renewable }))
            .await
    };
    let id = owner.id.as_str();
    db::query!("UPDATE gp247_admin_user SET password_change_required = 1 WHERE id = {id}")
        .update()
        .await
        .expect("ask for a new password");
    assert_refused(&read(&app, &token).await, 403, "password_change_required");
    let info = app
        .get(core("/info"))
        .header("authorization", format!("Bearer {token}"))
        .await;
    assert_refused(&info, 403, "password_change_required");
    let lines = log().await;
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines
            .iter()
            .all(|(_, _, input)| input.contains("password_change_required")),
        "{lines:?}"
    );
    let elsewhere = app
        .delete(core("/sessions/logout"))
        .header("authorization", format!("Bearer {token}"))
        .await;
    assert_refused(&elsewhere, 403, "password_change_required");
    let again = app
        .post(core("/login"))
        .json(json!({ "username": "owner", "password": api::PASSWORD }))
        .await;
    assert_refused(&again, 403, "password_change_required");
    assert_refused(&renew().await, 403, "password_change_required");
    db::query!("UPDATE gp247_admin_user SET password_change_required = 0 WHERE id = {id}")
        .update()
        .await
        .expect("no longer asked for");
    renew().await.assert_ok();
    app.post(core("/logout"))
        .header("authorization", format!("Bearer {token}"))
        .await
        .assert_ok();
}

/// Lines of the operation log: method, path and content, oldest first.
async fn log() -> Vec<(String, String, String)> {
    #[derive(db::FromRow)]
    struct Line {
        method: String,
        path: String,
        input: String,
    }
    db::query!("SELECT method, path, input FROM gp247_admin_log ORDER BY id")
        .select_as::<Line>()
        .await
        .expect("read the log")
        .into_iter()
        .map(|line| (line.method, line.path, line.input))
        .collect()
}

/// Reads and writes are recorded once each, without the secrets sent along.
#[laravel::test(app = with_reports)]
async fn every_request_leaves_a_line_in_the_operation_log(app: Application) {
    open_admin_api().await;
    support::grant_role(&support::staff("owner").await, "administrator").await;
    let token = token(&app, "owner").await;
    assert!(log().await.is_empty(), "signing in is no operation");
    read(&app, &token).await.assert_ok();
    write(&app, &token).await.assert_ok();
    let lines = log().await;
    let seen: Vec<_> = lines
        .iter()
        .map(|(method, path, _)| (method.as_str(), path.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            ("GET", "/api/v2/core/report/list"),
            ("POST", "/api/v2/core/report/7/note")
        ]
    );
    assert!(
        !lines[1].2.contains("hunter2") && !lines[1].2.contains(&token),
        "{}",
        lines[1].2
    );
}

/// A refused request leaves one line, not two; one without a valid token leaves none, because there is nobody to name.
#[laravel::test(app = with_reports)]
async fn a_refused_request_leaves_one_line(app: Application) {
    open_admin_api().await;
    support::staff("nobody").await;
    let token = token(&app, "nobody").await;
    read(&app, "gp247_at_unknown").await;
    assert!(log().await.is_empty());
    assert_refused(&read(&app, &token).await, 403, "forbidden");
    let lines = log().await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].2.contains("denied"), "{}", lines[0].2);
}

/// With the log switched off on the server the API records nothing either.
#[laravel::test(app = without_log)]
async fn a_site_without_the_log_records_nothing(app: Application) {
    open_admin_api().await;
    support::grant_role(&support::staff("owner").await, "administrator").await;
    read(&app, &token(&app, "owner").await).await.assert_ok();
    assert!(log().await.is_empty());
}

fn without_log() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(Reports);
        })
        .with_env("GP247_ADMIN_LOG", "false")
        .create()
}

/// Every route mounted the proper way has every gate; one mounted past it is found.
#[laravel::test(app = with_reports)]
async fn every_mounted_route_has_its_gates(app: Application) {
    assert_eq!(unguarded_api_routes(app.routes()), Vec::<String>::new());
}

#[laravel::test(app = with_a_hole)]
async fn a_route_mounted_past_the_gates_is_found(app: Application) {
    let found = unguarded_api_routes(app.routes());
    assert_eq!(found.len(), 7, "{found:?}");
    assert!(
        found.iter().all(|line| line.contains("/api/v2/core/secrets")),
        "{found:?}"
    );
}

/// An application that gives no name is listed by its user agent, cut to what the list can show.
#[laravel::test(app = with_reports)]
async fn an_application_without_a_name_is_listed_by_its_user_agent(app: Application) {
    open_admin_api().await;
    support::staff("owner").await;
    let agent = format!("Scanner/1.0 {}", "x".repeat(150));
    let answer = app
        .post(core("/login"))
        .header("user-agent", agent.as_str())
        .json(json!({ "username": "owner", "password": api::PASSWORD }))
        .await;
    let id = text(&api::data(&answer), "session_id");
    let name = db::query!("SELECT name FROM gp247_api_session WHERE id = {id}")
        .scalar::<String>()
        .await
        .expect("read");
    assert_eq!(name.as_deref(), Some(&agent[..100]));
}

/// A route that writes needs the right to write, even when its crate declared it as one that reads.
#[laravel::test(app = with_reports)]
async fn a_writing_route_declared_as_reading_still_needs_the_right_to_write(app: Application) {
    open_admin_api().await;
    support::grant_role(&support::staff("viewer").await, "view.all").await;
    let token = token(&app, "viewer").await;
    let answer = app
        .post(core("/report/mislabelled"))
        .header("authorization", format!("Bearer {token}"))
        .await;
    assert_refused(&answer, 403, "forbidden");
}
