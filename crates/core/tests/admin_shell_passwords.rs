//! Feature-Test: an administrator recovers a forgotten password by e-mail, changes it when asked to, and every new
//! password follows the policy the site owner saved for administrators.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-007
// @aidlc-story US-CMP-mail-link-configured-domain
// @aidlc-story US-admin-shell-password-policy-audiences
// @aidlc-story US-admin-shell-password-policy-single-source
// @aidlc-story US-admin-shell-password-as-typed
// @aidlc-adr ADR-admin-shell-admin-authentication

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::auth::ResetPasswordEmail;
use laravel::db;
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const LOGIN: &str = "/gp247_admin/auth/login";
const FORGOT: &str = "/gp247_admin/auth/forgot";
const RESET: &str = "/gp247_admin/auth/reset";
const CHANGE: &str = "/gp247_admin/auth/change-password";
const POLICY: &str = "/gp247_admin/password_policy";
const DASHBOARD: &str = "/gp247_admin";
const PASSWORD: &str = "Correct-Horse-9";
const NEW_PASSWORD: &str = "Brand new phrase 42";

/// Creates an administrator (rolled back with the test), with the default translations in place.
async fn administrator(username: &str, must_change: bool) -> AdminUser {
    support::seed_translations().await;
    let admin = create!(AdminUser {
        id: format!("AU-{username}"),
        username,
        password: PASSWORD,
        name: format!("Admin {username}"),
        email: format!("{username}@example.test"),
        password_change_required: i16::from(must_change),
    })
    .await
    .expect("create administrator");
    support::grant_role(&admin, "administrator").await;
    admin
}

/// Posts the sign-in form.
async fn sign_in(app: &Application, username: &str, password: &str) -> TestResponse {
    app.post(LOGIN)
        .from(LOGIN)
        .form([("username", username), ("password", password)])
        .await
}

/// Asks for a reset link and returns the token of the e-mail it queued.
async fn reset_token(app: &Application, mail: &mail::MailFake, email: &str) -> String {
    app.post(FORGOT)
        .from(FORGOT)
        .form([("email", email)])
        .await
        .assert_redirect_to(FORGOT);
    let emails = mail.queued::<ResetPasswordEmail>();
    emails.last().expect("a reset e-mail").mailable().token.clone()
}

/// Posts the reset form.
async fn reset(app: &Application, token: &str, username: &str, password: &str) -> TestResponse {
    let page = format!("{RESET}/{token}?username={username}");
    app.post(RESET)
        .from(page.as_str())
        .form([
            ("token", token),
            ("username", username),
            ("password", password),
            ("password_confirmation", password),
        ])
        .await
}

/// Stored value of an administrator password setting, if the owner saved one.
async fn stored_setting(key: &str) -> Option<String> {
    db::query!("SELECT value FROM gp247_admin_config WHERE key = {key} AND store_id = '0'")
        .scalar::<String>()
        .await
        .expect("select setting")
}

/// A reset link always points at the site's own address, even when it was asked for through a store domain,
/// so whoever runs that domain never receives the token.
#[laravel::test(app = support::create)]
async fn a_reset_link_always_points_at_the_site_address(app: Application) {
    assert_test_database().await;
    let mail = mail::fake();
    administrator("owner", false).await;
    support::insert_store("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V", "vendor", "vendor.example.com").await;

    app.post("http://vendor.example.com/gp247_admin/auth/forgot")
        .from("http://vendor.example.com/gp247_admin/auth/forgot")
        .form([("email", "owner@example.test")])
        .await
        .assert_redirect();
    mail.assert_queued_where::<ResetPasswordEmail>(|queued| {
        let url = &queued.mailable().url;
        url.starts_with("http://localhost/gp247_admin/auth/reset/") && !url.contains("vendor.example.com")
    });
}

/// A forgotten password is replaced through the e-mailed link, found by address in any letter case;
/// afterwards only the new password signs in.
#[laravel::test(app = support::create)]
async fn a_forgotten_password_is_replaced_through_the_emailed_link(app: Application) {
    assert_test_database().await;
    let mail = mail::fake();
    let admin = administrator("owner", false).await;

    let token = reset_token(&app, &mail, "OWNER@Example.test").await;
    mail.assert_queued_where::<ResetPasswordEmail>(|queued| {
        queued.has_to("owner@example.test") && queued.mailable().url.contains("username=owner")
    });
    let page = app
        .get(format!("{RESET}/{token}?username=owner"))
        .await
        .assert_ok()
        .assert_inertia();
    assert_crate_page(&page, "core::auth/ResetPassword", env!("CARGO_MANIFEST_DIR"));
    page.equals("username", "owner");

    reset(&app, &token, "owner", NEW_PASSWORD)
        .await
        .assert_redirect_to(LOGIN);
    sign_in(&app, "owner", PASSWORD).await.assert_guest();
    sign_in(&app, "owner", NEW_PASSWORD)
        .await
        .assert_redirect_to(DASHBOARD)
        .assert_authenticated_as(&admin);
}

/// An address that belongs to no administrator gets the same answer, and no e-mail leaves.
#[laravel::test(app = support::create)]
async fn an_unknown_address_gets_the_same_answer_and_no_email(app: Application) {
    assert_test_database().await;
    let mail = mail::fake();
    administrator("owner", false).await;

    app.post(FORGOT)
        .from(FORGOT)
        .form([("email", "stranger@example.test")])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .flash(
            "status",
            "If this email belongs to an administrator, a reset link has been sent to it.",
        );
    mail.assert_queued_times::<ResetPasswordEmail>(0);
}

/// A reset link works only for the active account it was sent to: posted with another administrator's username, an
/// unknown username, or once its own account is locked, it is refused like a wrong token and no password changes.
#[laravel::test(app = support::create)]
async fn a_reset_link_works_only_for_its_own_active_account(app: Application) {
    assert_test_database().await;
    let mail = mail::fake();
    administrator("owner", false).await;
    let other = administrator("second", false).await;
    let token = reset_token(&app, &mail, "owner@example.test").await;

    for username in ["second", "nobody"] {
        reset(&app, &token, username, NEW_PASSWORD)
            .await
            .assert_redirect_back_with_errors(&["password"]);
    }
    sign_in(&app, "second", PASSWORD)
        .await
        .assert_redirect_to(DASHBOARD)
        .assert_authenticated_as(&other);

    db::query!("UPDATE gp247_admin_user SET status = 0 WHERE username = 'owner'")
        .update()
        .await
        .expect("lock owner");
    reset(&app, &token, "owner", NEW_PASSWORD)
        .await
        .assert_redirect_back_with_errors(&["password"]);
    let hash = db::query!("SELECT password FROM gp247_admin_user WHERE username = 'owner'")
        .scalar::<String>()
        .await
        .expect("select password")
        .expect("owner exists");
    assert!(laravel::hash::check(PASSWORD, &hash).await, "the password is unchanged");
}

/// A new password that breaks the policy is refused and the link keeps working for a valid one.
#[laravel::test(app = support::create)]
async fn a_reset_password_breaking_the_policy_is_refused_and_the_link_still_works(app: Application) {
    assert_test_database().await;
    let mail = mail::fake();
    administrator("owner", false).await;
    let token = reset_token(&app, &mail, "owner@example.test").await;

    reset(&app, &token, "owner", "short-1")
        .await
        .assert_redirect_back_with_errors(&["password"]);
    sign_in(&app, "owner", "short-1").await.assert_guest();

    reset(&app, &token, "owner", NEW_PASSWORD)
        .await
        .assert_redirect_to(LOGIN);
}

/// An account flagged to change its password is held on the change screen until it does.
#[laravel::test(app = support::create)]
async fn an_account_asked_to_change_its_password_must_do_so_before_anything_else(app: Application) {
    assert_test_database().await;
    let admin = administrator("newcomer", true).await;

    let signed_in = sign_in(&app, "newcomer", PASSWORD).await;
    signed_in.assert_redirect_to(CHANGE);
    app.get(DASHBOARD)
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to(CHANGE);
    let page = app
        .get(CHANGE)
        .with_cookies_from(&signed_in)
        .await
        .assert_ok()
        .assert_inertia();
    assert_crate_page(&page, "core::auth/ChangePassword", env!("CARGO_MANIFEST_DIR"));
    page.equals("required", true);

    app.post(CHANGE)
        .from(CHANGE)
        .with_cookies_from(&signed_in)
        .form([
            ("current_password", PASSWORD),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_redirect_to(DASHBOARD);
    sign_in(&app, "newcomer", NEW_PASSWORD)
        .await
        .assert_redirect_to(DASHBOARD)
        .assert_authenticated_as(&admin);
}

/// Changing a password needs the current one.
#[laravel::test(app = support::create)]
async fn changing_a_password_needs_the_current_one(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", false).await;

    app.post(CHANGE)
        .from(CHANGE)
        .acting_as(&admin)
        .form([
            ("current_password", "Not-the-password-1"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_redirect_back_with_errors(&["current_password"]);
    sign_in(&app, "owner", PASSWORD).await.assert_redirect_to(DASHBOARD);
}

/// A password replaced while the form was on its way stays: whoever still knows the old one, such as the person the owner
/// wanted to shut out, does not put another in its place.
#[laravel::test(app = support::create)]
async fn a_password_replaced_meanwhile_is_not_overwritten(app: Application) {
    assert_test_database().await;
    let before = administrator("owner", true).await;
    let mut owner = before.clone();
    update!(owner {
        password: "The owner chose this 7"
    })
    .await
    .expect("replace the password");

    app.post(CHANGE)
        .from(CHANGE)
        .acting_as(&before)
        .form([
            ("current_password", PASSWORD),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_redirect_back_with_errors(&["current_password"]);

    let stored = AdminUser::find(&before.id).await.expect("read").expect("the account");
    assert!(stored.must_change_password(), "nothing else was written either");
    sign_in(&app, "owner", NEW_PASSWORD)
        .await
        .assert_redirect_back_with_errors(&["username"]);
    sign_in(&app, "owner", "The owner chose this 7")
        .await
        .assert_redirect_to(CHANGE);
}

/// Guessing the current password from a signed-in session is slowed down like the other password forms. The form then says
/// how long to wait, in the administrator's language, rather than giving way to an error page; even the right password does
/// not get through before that. A client that asks for JSON gets the usual `429`.
#[laravel::test(app = support::create)]
async fn guessing_the_current_password_is_rate_limited(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", false).await;
    let attempt = |current: &str| {
        app.post(CHANGE).from(CHANGE).acting_as(&admin).form([
            ("current_password", current),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
    };
    for _ in 0..6 {
        attempt("Not-the-password-1")
            .await
            .assert_redirect_back_with_errors(&["current_password"]);
    }

    attempt(PASSWORD)
        .await
        .assert_redirect_back_with_errors(&["current_password"])
        .assert_invalid_messages(&[("current_password", "Too many tries. Nothing was saved")]);
    app.post(CHANGE)
        .from(CHANGE)
        .acting_as(&admin)
        .with_session(serde_json::json!({ "locale": "vi" }))
        .form([("current_password", PASSWORD)])
        .await
        .assert_invalid_messages(&[("current_password", "Bạn đã gửi quá nhiều lần")]);
    let refused = app
        .post(CHANGE)
        .acting_as(&admin)
        .json(serde_json::json!({ "current_password": PASSWORD }))
        .await;
    refused.assert_status(429);
    assert!(refused.header("retry-after").is_some(), "says when to ask again");
    sign_in(&app, "owner", PASSWORD).await.assert_redirect_to(DASHBOARD);
}

/// A new password longer than 72 bytes (here 30 accented letters) is refused with a field error instead of
/// being cut short, and the old password keeps working.
#[laravel::test(app = support::create)]
async fn a_password_over_72_bytes_is_refused_instead_of_being_cut(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", false).await;
    let long = format!("Aa1!{}", "ệ".repeat(30));
    assert!(long.chars().count() <= 64 && long.len() > 72);

    app.post(CHANGE)
        .from(CHANGE)
        .acting_as(&admin)
        .form([
            ("current_password", PASSWORD),
            ("password", long.as_str()),
            ("password_confirmation", long.as_str()),
        ])
        .await
        .assert_redirect_back_with_errors(&["password"]);
    sign_in(&app, "owner", PASSWORD).await.assert_redirect_to(DASHBOARD);
}

/// The owner saves the administrators' policy and every new password follows it at once.
#[laravel::test(app = support::create)]
async fn a_saved_policy_applies_to_the_next_new_password(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", false).await;

    let page = app.get(POLICY).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::security/PasswordPolicy", env!("CARGO_MANIFEST_DIR"));
    page.equals("audiences.0.key", "admin")
        .equals("audiences.0.label", "Administrators")
        .equals("audiences.0.values.min", 12)
        .equals("bounds.lowest_min", 6);

    app.post(format!("{POLICY}/admin"))
        .from(POLICY)
        .acting_as(&admin)
        .form([("min", "14"), ("max", "40"), ("number", "true"), ("symbol", "true")])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .flash("status", "Saved successfully.")
        .equals("audiences.0.values.min", 14)
        .equals("audiences.0.values.number", true);
    assert_eq!(stored_setting("admin_password_max").await.as_deref(), Some("40"));

    app.post(CHANGE)
        .from(CHANGE)
        .acting_as(&admin)
        .form([
            ("current_password", PASSWORD),
            ("password", "no digits or symbols"),
            ("password_confirmation", "no digits or symbols"),
        ])
        .await
        .assert_redirect_back_with_errors(&["password"]);
}

/// Out-of-range values are refused as a whole: nothing is stored.
#[laravel::test(app = support::create)]
async fn out_of_range_policy_values_are_refused_and_nothing_is_stored(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", false).await;

    for (min, max, fields) in [
        ("5", "64", vec!["min"]),
        ("12", "73", vec!["max"]),
        ("30", "20", vec!["min"]),
    ] {
        app.post(format!("{POLICY}/admin"))
            .from(POLICY)
            .acting_as(&admin)
            .form([("min", min), ("max", max), ("letter", "true")])
            .await
            .assert_redirect_back_with_errors(&fields);
    }
    for key in ["admin_password_min", "admin_password_max", "admin_password_letter"] {
        assert_eq!(stored_setting(key).await, None, "{key} must not be stored");
    }
}

/// A policy audience nobody registered does not exist.
#[laravel::test(app = support::create)]
async fn saving_the_policy_of_an_unknown_audience_finds_nothing(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", false).await;

    app.post(format!("{POLICY}/robots"))
        .acting_as(&admin)
        .form([("min", "12"), ("max", "64")])
        .await
        .assert_not_found();
}
