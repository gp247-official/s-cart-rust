//! Feature-Test: a form posted after its CSRF token expired sends the administrator back to the form with a notice in
//! their language, never the "permission denied" page; other clients keep the framework's `403`.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-006

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::rbac::AdminAccessDenied;
use gp247_core::testing::assert_test_database;
use laravel::event;
use laravel::testing::prelude::*;
use serde_json::json;

const GENERAL: &str = "/gp247_admin/config/general";
const LOGIN: &str = "/gp247_admin/auth/login";
const EXPIRED_FLAG: &str = "gp247_page_expired";

/// A signed-in administrator, on a site with the default translations.
async fn administrator() -> AdminUser {
    support::seed_translations().await;
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;
    admin
}

/// An Inertia form post whose token expired returns to the form with `303` and the translated notice; the refusal
/// is not recorded as an RBAC denial.
#[laravel::test(app = support::create)]
async fn an_expired_admin_form_returns_to_the_form_with_a_notice(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let events = event::fake();

    let expired = app
        .post(GENERAL)
        .from(GENERAL)
        .acting_as(&admin)
        .header("sec-fetch-site", "cross-site")
        .header("x-inertia", "true")
        .form([("values[ADMIN_NAME]", "Changed")])
        .await;
    expired
        .assert_status(303)
        .assert_redirect_to(GENERAL)
        .assert_session_has(EXPIRED_FLAG, true);

    app.get(GENERAL)
        .acting_as(&admin)
        .with_cookies_from(&expired)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("pageExpired", "The page expired. Please submit the form again.");

    events.assert_not_dispatched::<AdminAccessDenied>();
}

/// The notice follows the administrator's language.
#[laravel::test(app = support::create)]
async fn the_expired_form_notice_is_in_the_administrators_language(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.get(GENERAL)
        .acting_as(&admin)
        .with_session(json!({ "locale": "vi", EXPIRED_FLAG: true }))
        .await
        .assert_ok()
        .assert_inertia()
        .equals("pageExpired", "Trang đã hết hạn. Vui lòng gửi lại biểu mẫu.");
}

/// The sign-in form left open until its session expired returns to the sign-in screen with the notice.
#[laravel::test(app = support::create)]
async fn an_expired_sign_in_form_returns_to_the_sign_in_screen_with_a_notice(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;

    let expired = app
        .post(LOGIN)
        .from(LOGIN)
        .header("sec-fetch-site", "cross-site")
        .header("x-inertia", "true")
        .form([("username", "owner"), ("password", "wrong")])
        .await;
    expired
        .assert_status(303)
        .assert_redirect_to(LOGIN)
        .assert_session_has(EXPIRED_FLAG, true);

    app.get(LOGIN)
        .with_cookies_from(&expired)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("pageExpired", "The page expired. Please submit the form again.");
}

/// Without Inertia (JSON clients, cross-site form posts) the framework's `403` stays, marked as a token mismatch.
#[laravel::test(app = support::create)]
async fn a_non_inertia_request_with_an_expired_token_keeps_the_403(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let events = event::fake();

    app.post(GENERAL)
        .from(GENERAL)
        .acting_as(&admin)
        .header("sec-fetch-site", "cross-site")
        .form([("values[ADMIN_NAME]", "Changed")])
        .await
        .assert_forbidden()
        .assert_header("x-csrf-error", "token-mismatch")
        .assert_session_missing(EXPIRED_FLAG);

    events.assert_not_dispatched::<AdminAccessDenied>();
}

/// A same-origin form post is not affected: it saves and shows the usual notice.
#[laravel::test(app = support::create)]
async fn a_valid_admin_form_is_not_treated_as_expired(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.post(GENERAL)
        .from(GENERAL)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .form([("values[ADMIN_NAME]", "Changed")])
        .await
        .assert_redirect_to(GENERAL)
        .assert_session_missing(EXPIRED_FLAG);

    app.get(GENERAL)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("pageExpired", serde_json::Value::Null);
}

/// An administrator refused by RBAC with a valid token still gets the refusal, not the expired-form notice.
#[laravel::test(app = support::create)]
async fn a_permission_refusal_is_not_mistaken_for_an_expired_form(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let staff = support::staff("clerk").await;
    let events = event::fake();

    app.post(GENERAL)
        .from(GENERAL)
        .acting_as(&staff)
        .header("x-inertia", "true")
        .form([("values[ADMIN_NAME]", "Changed")])
        .await
        .assert_forbidden()
        .assert_header_missing("x-csrf-error")
        .assert_session_missing(EXPIRED_FLAG);

    events.assert_dispatched::<AdminAccessDenied>();
}
