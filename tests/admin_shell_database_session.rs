//! Feature-Test: the admin sign-in and password reset work with the session driver the app runs with
//! (`SESSION_DRIVER=database`), not only with the in-memory driver the crate tests use. Administrator ids are
//! strings (`AU-…`), so the sessions table must store them as such.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-007
// @aidlc-story US-admin-shell-password-policy-single-source
// @aidlc-adr ADR-admin-shell-admin-authentication

use gp247_core::admin_shell::AdminUser;
use gp247_core::rbac::application::seed::{assign_role, seed_rbac};
use gp247_core::testing::assert_test_database;
use laravel::auth::ResetPasswordEmail;
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const LOGIN: &str = "/gp247_admin/auth/login";
const FORGOT: &str = "/gp247_admin/auth/forgot";
const RESET: &str = "/gp247_admin/auth/reset";
const DASHBOARD: &str = "/gp247_admin";
const PASSWORD: &str = "Correct-Horse-9";
const NEW_PASSWORD: &str = "Brand new phrase 42";

/// The app on the guarded test database, keeping sessions in the database as a deployed site does.
fn create_app() -> Application {
    app::testing::configure()
        .with_env("SESSION_DRIVER", "database")
        .create()
}

/// Creates an administrator (rolled back with the test), with the default translations in place.
async fn administrator() -> AdminUser {
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: PASSWORD,
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    seed_rbac("gp247_admin").await.expect("seed default roles");
    assign_role("owner", "administrator")
        .await
        .expect("assign role")
        .expect("known administrator and role");
    admin
}

/// Posts the sign-in form.
async fn sign_in(app: &Application) -> TestResponse {
    app.post(LOGIN)
        .from(LOGIN)
        .form([("username", "owner"), ("password", PASSWORD)])
        .await
}

/// Number of stored sessions that belong to the administrator.
async fn sessions_of_owner() -> i64 {
    db::query!("SELECT COUNT(*) FROM sessions WHERE user_id = 'AU-owner'")
        .scalar::<i64>()
        .await
        .expect("count sessions")
        .unwrap_or_default()
}

/// An administrator who signs in on a site keeping sessions in the database reaches the dashboard, and the
/// session is stored under the administrator's id.
#[laravel::test(app = create_app)]
async fn an_administrator_signed_in_with_database_sessions_reaches_the_dashboard(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let signed_in = sign_in(&app).await;
    signed_in.assert_redirect_to(DASHBOARD).assert_authenticated_as(&admin);
    app.get(DASHBOARD)
        .with_cookies_from(&signed_in)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(sessions_of_owner().await, 1);
}

/// Resetting a forgotten password signs the account out everywhere: every session stored for it is removed and
/// the browsers that were signed in are sent back to the sign-in screen.
#[laravel::test(app = create_app)]
async fn resetting_a_password_signs_out_the_other_sessions_of_the_account(app: Application) {
    assert_test_database().await;
    let mail = mail::fake();
    administrator().await;
    let office = sign_in(&app).await;
    office.assert_redirect_to(DASHBOARD);
    let laptop = sign_in(&app).await;
    laptop.assert_redirect_to(DASHBOARD);
    assert_eq!(sessions_of_owner().await, 2);

    app.post(FORGOT)
        .from(FORGOT)
        .form([("email", "owner@example.test")])
        .await
        .assert_redirect_to(FORGOT);
    let token = mail
        .queued::<ResetPasswordEmail>()
        .last()
        .expect("a reset e-mail")
        .mailable()
        .token
        .clone();
    let page = format!("{RESET}/{token}?username=owner");
    app.post(RESET)
        .from(page.as_str())
        .form([
            ("token", token.as_str()),
            ("username", "owner"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_redirect_to(LOGIN);

    assert_eq!(sessions_of_owner().await, 0);
    for browser in [&office, &laptop] {
        app.get(DASHBOARD)
            .with_cookies_from(browser)
            .await
            .assert_redirect_to(LOGIN);
    }
}
