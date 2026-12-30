//! Feature-Test (app level, real session driver — RISK-TECH-test-driver-divergence): every admin route of the
//! S-Cart app runs the RBAC fence, and a staff member with a narrow permission opens only the screen granted.
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization
// @aidlc-story US-RBAC-001
// @aidlc-adr ADR-rbac-admin-route-fence

use gp247_core::admin_shell::{AdminRegistry, AdminUser};
use gp247_core::rbac::application::snapshot::RbacStore;
use gp247_core::rbac::unfenced_admin_routes;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

const PREFIX: &str = "/gp247_admin";

/// The app on the guarded test database, keeping sessions in the database as a deployed site does.
fn create_app() -> Application {
    app::testing::configure()
        .with_env("SESSION_DRIVER", "database")
        .create()
}

/// Every route the app serves under the admin prefix, from every crate, is fenced and declared.
#[laravel::test(app = create_app)]
async fn every_admin_route_of_the_app_is_fenced(app: Application) {
    let registry = laravel::resolve::<AdminRegistry>().await.expect("registry");
    assert!(app.routes().iter().any(|route| route.uri.starts_with(PREFIX)));

    let unfenced = unfenced_admin_routes(app.routes(), &registry, PREFIX);

    assert!(unfenced.is_empty(), "{unfenced:#?}");
}

/// A staff member allowed to read the server information opens it and nothing else.
#[laravel::test(app = create_app)]
async fn a_staff_member_with_a_narrow_permission_opens_only_that_screen(app: Application) {
    assert_test_database().await;
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    let staff = create!(AdminUser {
        id: "AU-clerk",
        username: "clerk",
        password: "Correct-Horse-9",
        name: "Clerk",
        email: "clerk@example.test",
    })
    .await
    .expect("create staff");
    let permission = db::query!(
        "INSERT INTO gp247_admin_permission (name, slug, http_uri)
         VALUES ('Server info', 'server_info.view', 'GET::gp247_admin/server_info') RETURNING id"
    )
    .scalar::<i32>()
    .await
    .expect("insert permission")
    .expect("permission id");
    db::query!("INSERT INTO gp247_admin_user_permission (user_id, permission_id) VALUES ('AU-clerk', {permission})")
        .update()
        .await
        .expect("grant permission");
    laravel::resolve::<RbacStore>()
        .await
        .expect("RBAC store")
        .invalidate()
        .await
        .expect("bump RBAC version");

    app.get("/gp247_admin/server_info").acting_as(&staff).await.assert_ok();
    app.get("/gp247_admin/password_policy")
        .acting_as(&staff)
        .await
        .assert_forbidden();
    app.get(PREFIX)
        .acting_as(&staff)
        .await
        .assert_redirect_to("/gp247_admin/default");
}
