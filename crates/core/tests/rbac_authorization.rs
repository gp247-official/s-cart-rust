//! Feature-Test: every admin request is decided by the administrator's roles and permissions — administrators
//! open everything, `view.all` reads but never saves, staff open exactly what their `http_uri` grants, and a
//! change of grants applies to the very next request.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-001
// @aidlc-story US-rbac-handler-authorization
// @aidlc-adr ADR-rbac-single-authorization-decision
// @aidlc-adr ADR-rbac-admin-route-fence
// @aidlc-adr ADR-rbac-effective-permission-cache

mod support;

use gp247_core::admin_shell::admin_slots;
use gp247_core::admin_shell::domain::route_rule::RouteRule;
use gp247_core::admin_shell::mount_admin;
use gp247_core::rbac::AdminAccessDenied;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::axum::http::Method;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::event;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use serde_json::json;

const HOME: &str = "/gp247_admin";
const SERVER_INFO: &str = "/gp247_admin/server_info";
const POLICY: &str = "/gp247_admin/password_policy";
const SAVE_POLICY: &str = "/gp247_admin/password_policy/admin";

/// A crate with a screen only administrators may open.
struct SecretsProvider;

impl ServiceProvider for SecretsProvider {
    /// Declares the secrets screen as administrator-only.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config)
            .route(RouteRule::new("secrets").administrator_only())
            .route(RouteRule::new("payroll").view_all_denied());
    }

    /// Mounts the secrets screen through the admin shell.
    fn register(&self, app: &mut Registrar) {
        mount_admin(
            app,
            true,
            |_| {},
            |route| {
                route.get("/secrets", async || "secrets");
                route.get("/payroll", async || "payroll");
            },
        );
    }
}

/// Test application with the secrets crate installed.
fn with_secrets() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(SecretsProvider);
        })
        .create()
}

/// The policy form as the screen posts it.
const POLICY_FORM: [(&str, &str); 5] = [
    ("min_length", "8"),
    ("require_uppercase", "1"),
    ("require_lowercase", "1"),
    ("require_number", "1"),
    ("require_symbol", "0"),
];

/// An administrator opens and saves every declared screen.
#[laravel::test(app = support::create)]
async fn an_administrator_opens_and_saves_every_admin_screen(app: Application) {
    assert_test_database().await;
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;

    app.get(HOME).acting_as(&admin).await.assert_ok();
    app.get(SERVER_INFO).acting_as(&admin).await.assert_ok();
    app.get(POLICY).acting_as(&admin).await.assert_ok();
    app.post(SAVE_POLICY)
        .acting_as(&admin)
        .from(POLICY)
        .form(POLICY_FORM)
        .await
        .assert_redirect();
}

/// A staff member opens only the screens their permission names; anything else shows the refusal page.
#[laravel::test(app = support::create)]
async fn a_staff_member_opens_only_the_screens_their_permission_names(app: Application) {
    assert_test_database().await;
    let staff = support::staff("clerk").await;
    support::grant_permission(&staff, "server_info.view", "GET::gp247_admin/server_info").await;

    app.get(SERVER_INFO).acting_as(&staff).await.assert_ok();
    let page = app
        .get(POLICY)
        .acting_as(&staff)
        .await
        .assert_forbidden()
        .assert_inertia();
    assert_crate_page(&page, "core::Deny", env!("CARGO_MANIFEST_DIR"));
    page.equals("path", POLICY).equals("method", "GET");
    app.post(SAVE_POLICY)
        .acting_as(&staff)
        .form(POLICY_FORM)
        .await
        .assert_forbidden();
}

/// A permission written for a route template (`{audience}`) lets the staff member save through that route.
#[laravel::test(app = support::create)]
async fn a_permission_on_a_route_template_grants_that_route(app: Application) {
    assert_test_database().await;
    let staff = support::staff("policy_editor").await;
    support::grant_permission(&staff, "policy.save", "POST::gp247_admin/password_policy/{audience}").await;

    app.post(SAVE_POLICY)
        .acting_as(&staff)
        .from(POLICY)
        .form(POLICY_FORM)
        .await
        .assert_redirect();
    app.get(POLICY).acting_as(&staff).await.assert_forbidden();
}

/// Without the dashboard permission the admin home sends the staff member to the landing page, which opens.
#[laravel::test(app = support::create)]
async fn without_the_dashboard_permission_the_home_page_leads_to_the_landing_page(app: Application) {
    assert_test_database().await;
    let staff = support::staff("newcomer").await;

    app.get(HOME)
        .acting_as(&staff)
        .await
        .assert_redirect_to("/gp247_admin/default");
    let page = app
        .get("/gp247_admin/default")
        .acting_as(&staff)
        .await
        .assert_ok()
        .assert_inertia();
    assert_crate_page(&page, "core::Default", env!("CARGO_MANIFEST_DIR"));
    app.get("/gp247_admin/deny").acting_as(&staff).await.assert_ok();
    app.get("/gp247_admin/auth/change-password")
        .acting_as(&staff)
        .await
        .assert_ok();
}

/// `view.all` reads every screen but cannot save anything.
#[laravel::test(app = support::create)]
async fn the_view_all_role_reads_every_screen_but_cannot_save(app: Application) {
    assert_test_database().await;
    let viewer = support::staff("auditor").await;
    support::grant_role(&viewer, "view.all").await;

    app.get(HOME).acting_as(&viewer).await.assert_ok();
    app.get(POLICY).acting_as(&viewer).await.assert_ok();
    app.post(SAVE_POLICY)
        .acting_as(&viewer)
        .form(POLICY_FORM)
        .await
        .assert_forbidden();
}

/// An administrator-only screen stays closed to staff holding a permission on every path.
#[laravel::test(app = with_secrets)]
async fn an_administrator_only_screen_stays_closed_to_broad_permissions(app: Application) {
    assert_test_database().await;
    let staff = support::staff("broad").await;
    support::grant_permission(&staff, "everything", "ANY::gp247_admin/*").await;
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;

    app.get(SERVER_INFO).acting_as(&staff).await.assert_ok();
    app.get("/gp247_admin/secrets")
        .acting_as(&staff)
        .await
        .assert_forbidden();
    app.get("/gp247_admin/secrets").acting_as(&admin).await.assert_ok();
}

/// A JSON client is refused with a machine-readable code instead of a page.
#[laravel::test(app = support::create)]
async fn a_json_client_is_refused_with_the_forbidden_code(app: Application) {
    assert_test_database().await;
    let staff = support::staff("api_clerk").await;

    app.get(SERVER_INFO)
        .acting_as(&staff)
        .header("Accept", "application/json")
        .await
        .assert_forbidden()
        .assert_exact_json(json!({ "code": "forbidden" }));
}

/// Revoking a permission closes the screen on the next request, without waiting for a cache to expire.
#[laravel::test(app = support::create)]
async fn a_revoked_permission_closes_the_screen_on_the_next_request(app: Application) {
    assert_test_database().await;
    let staff = support::staff("temp").await;
    support::grant_permission(&staff, "server_info.view", "GET::gp247_admin/server_info").await;
    app.get(SERVER_INFO).acting_as(&staff).await.assert_ok();

    support::revoke_permissions(&staff).await;

    app.get(SERVER_INFO).acting_as(&staff).await.assert_forbidden();
}

/// Every refusal is announced with who asked, what and why, for the activity log.
#[laravel::test(app = support::create)]
async fn a_refusal_is_announced_for_the_activity_log(app: Application) {
    assert_test_database().await;
    let staff = support::staff("curious").await;
    let events = event::fake();

    app.get(SERVER_INFO).acting_as(&staff).await.assert_forbidden();

    events.assert_dispatched_where::<AdminAccessDenied>(|event| {
        event.admin_id.as_deref() == Some("AU-curious")
            && event.method == "GET"
            && event.path == SERVER_INFO
            && event.reason == "no_permission"
    });
}

/// A screen marked as hidden from `view.all` stays closed to it, while a matching permission still opens it.
#[laravel::test(app = with_secrets)]
async fn a_screen_hidden_from_view_all_stays_closed_to_it(app: Application) {
    assert_test_database().await;
    let viewer = support::staff("auditor").await;
    support::grant_role(&viewer, "view.all").await;
    let accountant = support::staff("accountant").await;
    support::grant_permission(&accountant, "payroll", "GET::gp247_admin/payroll").await;

    app.get("/gp247_admin/payroll")
        .acting_as(&viewer)
        .await
        .assert_forbidden();
    app.get("/gp247_admin/payroll").acting_as(&accountant).await.assert_ok();
}

/// A `HEAD` request is checked as a read: a `GET` permission allows it, and it never needs a write permission.
#[laravel::test(app = support::create)]
async fn a_head_request_is_checked_as_a_read(app: Application) {
    assert_test_database().await;
    let staff = support::staff("reader").await;
    support::grant_permission(&staff, "server_info.view", "GET::gp247_admin/server_info").await;

    app.request(Method::HEAD, SERVER_INFO)
        .acting_as(&staff)
        .await
        .assert_ok();
    app.request(Method::HEAD, POLICY)
        .acting_as(&staff)
        .await
        .assert_forbidden();
}

/// The configuration hub sends a staff member to the first tab they may open, and refuses one who may open none.
#[laravel::test(app = support::create)]
async fn the_configuration_hub_opens_only_tabs_the_staff_member_may_view(app: Application) {
    assert_test_database().await;
    let staff = support::staff("hub_only").await;
    support::grant_permission(&staff, "config.hub", "GET::gp247_admin/config").await;
    let events = event::fake();

    let page = app
        .get("/gp247_admin/config")
        .acting_as(&staff)
        .await
        .assert_forbidden()
        .assert_inertia();
    assert_crate_page(&page, "core::Deny", env!("CARGO_MANIFEST_DIR"));
    page.equals("path", "/gp247_admin/config");
    events.assert_dispatched_where::<AdminAccessDenied>(|event| {
        event.path == "/gp247_admin/config" && event.reason == "no_permission"
    });
}
