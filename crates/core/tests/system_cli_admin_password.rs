//! Feature-Test: the site owner, locked out of the admin area, resets an administrator's password from the
//! command line; the change asks for confirmation, signs the account out everywhere and never echoes a
//! typed password.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-admin-password-reset
// @aidlc-story US-CLI-005
// @aidlc-adr ADR-system-cli-confirmation-gate
// @aidlc-adr ADR-system-cli-password-input

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::system_cli::infrastructure::commands::{
    NEW_PASSWORD_AGAIN_PROMPT, NEW_PASSWORD_PROMPT, RESET_QUESTION,
};
use gp247_core::testing::assert_test_database;
use laravel::auth::ResetPasswordEmail;
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

const LOGIN: &str = "/gp247_admin/auth/login";
const DASHBOARD: &str = "/gp247_admin";
const FORGOT: &str = "/gp247_admin/auth/forgot";
const RESET: &str = "/gp247_admin/auth/reset";
const OLD_PASSWORD: &str = "Correct-Horse-9";
const NEW_PASSWORD: &str = "Battery-Staple-42";

/// Creates an administrator (rolled back with the test), with the default translations in place.
async fn administrator(username: &str, status: i32) -> AdminUser {
    support::seed_translations().await;
    create!(AdminUser {
        id: format!("AU-{username}"),
        username,
        password: OLD_PASSWORD,
        name: format!("Admin {username}"),
        email: format!("{username}@example.test"),
        status,
    })
    .await
    .expect("create administrator")
}

/// Stored password hash of `username`.
async fn password_hash(username: &str) -> String {
    db::query!("SELECT password FROM gp247_admin_user WHERE username = {username}")
        .scalar::<String>()
        .await
        .expect("read password hash")
        .unwrap_or_default()
}

/// Account status of `username` (1 active, 0 locked).
async fn status(username: &str) -> i32 {
    db::query!("SELECT status::int4 FROM gp247_admin_user WHERE username = {username}")
        .scalar::<i32>()
        .await
        .expect("read status")
        .unwrap_or_default()
}

/// Posts the sign-in form.
async fn sign_in(app: &Application, username: &str, password: &str) -> TestResponse {
    app.post(LOGIN)
        .from(LOGIN)
        .with_ip([198, 51, 100, 20])
        .form([("username", username), ("password", password)])
        .await
}

/// The one JSON envelope a `--json` run printed.
fn envelope(output: &str) -> Value {
    let lines: Vec<&str> = output.lines().filter(|line| !line.trim().is_empty()).collect();
    assert_eq!(
        lines.len(),
        1,
        "expected exactly one JSON line on stdout, got: {output}"
    );
    serde_json::from_str(lines[0]).unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {output}"))
}

/// With `--force --json` a strong password is generated and shown once; it signs in, and the browser that
/// was signed in with the old password is signed out.
#[laravel::test(app = support::create)]
async fn a_generated_password_signs_in_and_signs_out_every_old_session(app: Application) {
    assert_test_database().await;
    administrator("owner", 1).await;
    let signed_in = sign_in(&app, "owner", OLD_PASSWORD).await;
    signed_in.assert_redirect_to(DASHBOARD);

    let result = app
        .command_args(["gp247:admin-password", "owner", "--force", "--json"])
        .await;
    result.assert_successful();
    let envelope = envelope(result.output());
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["data"]["username"], "owner");
    assert_eq!(envelope["data"]["sessions_revoked"], true);
    let password = envelope["data"]["password"]
        .as_str()
        .expect("generated password")
        .to_string();
    assert!(password.chars().count() >= 8, "{password}");

    app.get(DASHBOARD)
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to(LOGIN);
    sign_in(&app, "owner", &password).await.assert_redirect_to(DASHBOARD);
    sign_in(&app, "owner", OLD_PASSWORD).await.assert_guest();
}

/// The owner types the new password twice at hidden prompts and confirms; the password is never printed.
#[laravel::test(app = support::create)]
async fn a_typed_password_is_confirmed_and_never_printed(app: Application) {
    assert_test_database().await;
    administrator("owner", 1).await;

    let result = app
        .command_args(["gp247:admin-password", "Owner", "--password-stdin"])
        .expects_password(NEW_PASSWORD_PROMPT, NEW_PASSWORD)
        .expects_password(NEW_PASSWORD_AGAIN_PROMPT, NEW_PASSWORD)
        .expects_confirmation(RESET_QUESTION, true)
        .await;
    result
        .assert_successful()
        .assert_error_output_contains("Password of `owner` reset");
    assert!(!result.output().contains(NEW_PASSWORD) && !result.error_output().contains(NEW_PASSWORD));

    sign_in(&app, "owner", NEW_PASSWORD).await.assert_redirect_to(DASHBOARD);
}

/// Answering no at the confirmation changes nothing and is not an error.
#[laravel::test(app = support::create)]
async fn declining_the_confirmation_changes_nothing(app: Application) {
    assert_test_database().await;
    administrator("owner", 1).await;
    let before = password_hash("owner").await;

    app.command_args(["gp247:admin-password", "owner"])
        .expects_confirmation(RESET_QUESTION, false)
        .await
        .assert_successful()
        .assert_error_output_contains("nothing was changed");
    assert_eq!(password_hash("owner").await, before);
}

/// A script (`--json`) without `--force` is refused before anything changes, with a code it can match.
#[laravel::test(app = support::create)]
async fn a_script_must_pass_force_to_reset_a_password(app: Application) {
    assert_test_database().await;
    administrator("owner", 1).await;
    let before = password_hash("owner").await;

    let result = app.command_args(["gp247:admin-password", "owner", "--json"]).await;
    result.assert_exit_code(1);
    let envelope = envelope(result.output());
    assert_eq!(envelope["error"]["code"], "confirmation_required");
    assert_eq!(password_hash("owner").await, before);
}

/// An unknown name is reported with its own code, and nothing is created.
#[laravel::test(app = support::create)]
async fn an_unknown_administrator_is_reported(app: Application) {
    assert_test_database().await;
    administrator("owner", 1).await;

    let result = app
        .command_args(["gp247:admin-password", "nobody", "--force", "--json"])
        .await;
    result.assert_exit_code(1);
    let envelope = envelope(result.output());
    assert_eq!(envelope["error"]["code"], "user_not_found");
    assert_eq!(envelope["data"], serde_json::json!({}));
}

/// A weak typed password, or two different ones, are refused without being echoed; nothing changes.
#[laravel::test(app = support::create)]
async fn weak_or_mismatched_passwords_are_refused_without_echo(app: Application) {
    assert_test_database().await;
    administrator("owner", 1).await;
    let before = password_hash("owner").await;

    let weak = app
        .command_args(["gp247:admin-password", "owner", "--password-stdin", "--force", "--json"])
        .expects_password(NEW_PASSWORD_PROMPT, "abc")
        .expects_password(NEW_PASSWORD_AGAIN_PROMPT, "abc")
        .await;
    weak.assert_exit_code(1);
    let envelope_weak = envelope(weak.output());
    assert_eq!(envelope_weak["error"]["code"], "invalid_password");
    assert!(
        envelope_weak["data"]["errors"]["password"]
            .as_array()
            .is_some_and(|e| !e.is_empty())
    );
    assert!(!weak.output().contains("\"abc\""));

    let mismatch = app
        .command_args(["gp247:admin-password", "owner", "--password-stdin", "--force", "--json"])
        .expects_password(NEW_PASSWORD_PROMPT, NEW_PASSWORD)
        .expects_password(NEW_PASSWORD_AGAIN_PROMPT, "Battery-Staple-43")
        .await;
    mismatch.assert_exit_code(1);
    assert_eq!(envelope(mismatch.output())["error"]["code"], "invalid_password");
    assert!(!mismatch.output().contains(NEW_PASSWORD));

    assert_eq!(password_hash("owner").await, before);
}

/// Resetting a locked account's password warns that it stays locked; the reset does not unlock it.
#[laravel::test(app = support::create)]
async fn a_locked_account_stays_locked_after_a_reset(app: Application) {
    assert_test_database().await;
    administrator("locked", 0).await;

    let result = app
        .command_args(["gp247:admin-password", "locked", "--force", "--json"])
        .await;
    result.assert_successful();
    let envelope = envelope(result.output());
    let warnings = envelope["warnings"].as_array().expect("warnings");
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap_or_default().contains("locked")),
        "{warnings:?}"
    );
    assert_eq!(status("locked").await, 0);
}

/// A reset link e-mailed before the owner resets the password from the command line no longer works, so
/// whoever reads that mailbox cannot take the account back.
#[laravel::test(app = support::create)]
async fn a_reset_link_sent_earlier_stops_working_after_a_command_line_reset(app: Application) {
    assert_test_database().await;
    let mail = mail::fake();
    administrator("owner", 1).await;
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

    let result = app
        .command_args(["gp247:admin-password", "owner", "--force", "--json"])
        .await;
    result.assert_successful();
    let password = envelope(result.output())["data"]["password"]
        .as_str()
        .expect("password")
        .to_string();

    let page = format!("{RESET}/{token}?username=owner");
    app.post(RESET)
        .from(page.as_str())
        .form([
            ("token", token.as_str()),
            ("username", "owner"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await;
    sign_in(&app, "owner", NEW_PASSWORD).await.assert_guest();
    sign_in(&app, "owner", &password).await.assert_redirect_to(DASHBOARD);
}

/// Names that differ only in letter case are not guessed: the exact name is reset, any other spelling is
/// refused with the matching names listed.
#[laravel::test(app = support::create)]
async fn names_differing_only_in_letter_case_need_the_exact_name(app: Application) {
    assert_test_database().await;
    administrator("admin", 1).await;
    administrator("Admin", 1).await;
    let before = password_hash("Admin").await;

    let ambiguous = app
        .command_args(["gp247:admin-password", "ADMIN", "--force", "--json"])
        .await;
    ambiguous.assert_exit_code(1);
    let envelope_ambiguous = envelope(ambiguous.output());
    assert_eq!(envelope_ambiguous["error"]["code"], "invalid_input");
    assert!(envelope_ambiguous["data"]["errors"]["username"].is_array());

    app.command_args(["gp247:admin-password", "admin", "--force", "--json"])
        .await
        .assert_successful();
    assert_eq!(password_hash("Admin").await, before);
}
