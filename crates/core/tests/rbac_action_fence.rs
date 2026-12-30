//! Feature-Test: a crate or plugin adds an action fence in front of every admin authorization; a veto refuses
//! the request even for administrators, and a fence that fails or panics refuses it too (fail-closed).
// @aidlc-unit rbac
// @aidlc-story US-RBAC-action-fence-fail-closed
// @aidlc-adr ADR-rbac-action-fence-seam

mod support;

use std::sync::Arc;

use gp247_core::admin_shell::AdminUser;
use gp247_core::rbac::domain::decision::AccessRequest;
use gp247_core::rbac::{ActionFence, AdminAccessDenied, FenceFuture, action_fences};
use gp247_core::testing::assert_test_database;
use laravel::config::{Config, Env};
use laravel::event;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;

const SERVER_INFO: &str = "/gp247_admin/server_info";
const POLICY: &str = "/gp247_admin/password_policy";

/// How the test fence behaves on the server information screen.
#[derive(Clone, Copy)]
enum Behaviour {
    Veto,
    Fail,
    Panic,
}

/// A fence that acts on the server information screen only, or on every admin path.
struct TestFence {
    behaviour: Behaviour,
    everywhere: bool,
}

impl ActionFence for TestFence {
    /// Vetoes, fails or panics on `server_info` (or everywhere); no opinion elsewhere.
    fn veto<'a>(&'a self, _admin: &'a AdminUser, request: &'a AccessRequest<'a>) -> FenceFuture<'a> {
        Box::pin(async move {
            if !self.everywhere && !request.path.ends_with("/server_info") {
                return Ok(None);
            }
            match self.behaviour {
                Behaviour::Veto => Ok(Some("maintenance".to_string())),
                Behaviour::Fail => Err(laravel::Error::msg("fence storage unreachable")),
                Behaviour::Panic => panic!("fence bug"),
            }
        })
    }
}

/// A crate registering the fence from its `config` hook.
struct FenceProvider(Behaviour, bool);

impl ServiceProvider for FenceProvider {
    /// Adds the fence.
    fn config(&self, config: &mut Config, _env: &Env) {
        action_fences(config).push(Arc::new(TestFence {
            behaviour: self.0,
            everywhere: self.1,
        }));
    }
}

/// Test application with a fence behaving as `behaviour`, on `server_info` or on every path.
fn with_fence(behaviour: Behaviour, everywhere: bool) -> Application {
    support::configure()
        .with_providers(move |providers| {
            providers.add(FenceProvider(behaviour, everywhere));
        })
        .create()
}

fn vetoing() -> Application {
    with_fence(Behaviour::Veto, false)
}

fn failing() -> Application {
    with_fence(Behaviour::Fail, false)
}

fn panicking() -> Application {
    with_fence(Behaviour::Panic, false)
}

fn vetoing_everywhere() -> Application {
    with_fence(Behaviour::Veto, true)
}

fn failing_everywhere() -> Application {
    with_fence(Behaviour::Fail, true)
}

/// An administrator signed in for the test.
async fn administrator() -> AdminUser {
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;
    admin
}

/// A fence veto refuses even an administrator, with the fence's reason, and leaves other screens open.
#[laravel::test(app = vetoing)]
async fn a_fence_veto_refuses_even_an_administrator(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let events = event::fake();

    app.get(SERVER_INFO).acting_as(&admin).await.assert_forbidden();
    app.get(POLICY).acting_as(&admin).await.assert_ok();

    events.assert_dispatched_where::<AdminAccessDenied>(|event| event.reason == "action_fence:maintenance");
}

/// A fence that returns an error refuses the request instead of letting it through.
#[laravel::test(app = failing)]
async fn a_failing_fence_refuses_the_request(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let events = event::fake();

    app.get(SERVER_INFO).acting_as(&admin).await.assert_forbidden();

    events.assert_dispatched_where::<AdminAccessDenied>(|event| event.reason == "action_fence_error");
}

/// A fence that panics refuses the request with 403, and the application keeps serving the next one.
#[laravel::test(app = panicking)]
async fn a_panicking_fence_refuses_the_request_and_the_site_keeps_running(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.get(SERVER_INFO).acting_as(&admin).await.assert_forbidden();
    app.get(POLICY).acting_as(&admin).await.assert_ok();
}

/// Without any fence registered, the decision is the roles' and permissions' alone.
#[laravel::test(app = support::create)]
async fn without_fences_the_roles_decide_alone(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.get(SERVER_INFO).acting_as(&admin).await.assert_ok();
}

/// A fence that fails on every path still lets an administrator sign out: sign-out is always allowed and never
/// reaches the fences, so a broken fence cannot trap anyone in a session.
#[laravel::test(app = failing_everywhere)]
async fn a_failing_fence_still_lets_an_administrator_sign_out(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.get(POLICY).acting_as(&admin).await.assert_forbidden();
    app.post("/gp247_admin/auth/logout")
        .acting_as(&admin)
        .await
        .assert_redirect_to("/gp247_admin/auth/login");
}

/// A fence that vetoes every path still lets an administrator open the change-password screen.
#[laravel::test(app = vetoing_everywhere)]
async fn a_vetoing_fence_still_lets_an_administrator_change_password(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.get(POLICY).acting_as(&admin).await.assert_forbidden();
    app.get("/gp247_admin/auth/change-password")
        .acting_as(&admin)
        .await
        .assert_ok();
}
