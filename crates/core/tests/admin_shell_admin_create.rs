//! Feature-Test: the site owner creates the first administrator from the command line; the password is typed
//! at a hidden prompt, follows the administrators' policy, and names or addresses already taken are refused.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-007
// @aidlc-story US-admin-shell-password-policy-single-source
// @aidlc-adr ADR-admin-shell-admin-authentication

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;

const PROMPT: &str = "Password of the new administrator";
const PASSWORD: &str = "Correct-Horse-9";

/// Number of administrators stored.
async fn administrators() -> i64 {
    db::query!("SELECT count(*)::int8 FROM gp247_admin_user")
        .scalar::<i64>()
        .await
        .expect("count administrators")
        .unwrap_or_default()
}

/// The new administrator signs in with the password typed at the prompt.
#[laravel::test(app = support::create)]
async fn the_owner_creates_an_administrator_who_can_sign_in(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;

    app.command_args([
        "gp247:admin-create",
        "--username",
        "owner",
        "--email",
        "Owner@Example.test",
    ])
    .expects_password(PROMPT, PASSWORD)
    .await
    .assert_successful()
    .assert_error_output_contains("Administrator `owner` created.");

    let admin = AdminUser::first_where(AdminUser::username.eq("owner"))
        .await
        .unwrap()
        .expect("stored administrator");
    assert!(admin.id.starts_with("AU"), "{}", admin.id);
    assert_eq!(
        (admin.name.as_str(), admin.email.as_str()),
        ("owner", "Owner@Example.test")
    );
    app.post("/gp247_admin/auth/login")
        .from("/gp247_admin/auth/login")
        .form([("username", "owner"), ("password", PASSWORD)])
        .await
        .assert_redirect_to("/gp247_admin")
        .assert_authenticated_as(&admin);
}

/// A taken name or address (in any letter case), an invalid name or a weak password create nothing.
#[laravel::test(app = support::create)]
async fn taken_names_invalid_names_and_weak_passwords_create_nothing(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    app.command_args([
        "gp247:admin-create",
        "--username",
        "owner",
        "--email",
        "owner@example.test",
    ])
    .expects_password(PROMPT, PASSWORD)
    .await
    .assert_successful();

    for (username, email, password, field) in [
        ("owner", "other@example.test", PASSWORD, "username"),
        ("Owner", "capital@example.test", PASSWORD, "username"),
        ("other", "OWNER@example.test", PASSWORD, "email"),
        ("no spaces allowed", "spaces@example.test", PASSWORD, "username"),
        ("weak", "weak@example.test", "short", "password"),
    ] {
        app.command_args(["gp247:admin-create", "--username", username, "--email", email])
            .expects_password(PROMPT, password)
            .await
            .assert_failed()
            .assert_error_output_contains(&format!("{field}:"));
    }
    assert_eq!(administrators().await, 1);
}
