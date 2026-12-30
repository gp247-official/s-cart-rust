//! Feature-Test: an administrator signs in to the admin area, is told nothing about which part was wrong, is
//! slowed down after repeated failures, and signs in with the password exactly as typed.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-007
// @aidlc-story US-AUI-admin-login-throttle
// @aidlc-story US-admin-shell-password-as-typed
// @aidlc-adr ADR-admin-shell-admin-authentication

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const LOGIN: &str = "/gp247_admin/auth/login";
const DASHBOARD: &str = "/gp247_admin";
const PASSWORD: &str = "Correct-Horse-9";

/// Creates an administrator (rolled back with the test), with the default translations in place.
async fn administrator(username: &str, password: &str, status: i32) -> AdminUser {
    support::seed_translations().await;
    let admin = create!(AdminUser {
        id: format!("AU-{username}"),
        username,
        password,
        name: format!("Admin {username}"),
        email: format!("{username}@example.test"),
        status,
    })
    .await
    .expect("create administrator");
    support::grant_role(&admin, "administrator").await;
    admin
}

/// Posts the sign-in form from the sign-in page.
async fn sign_in(app: &Application, username: &str, password: &str, ip: [u8; 4]) -> TestResponse {
    app.post(LOGIN)
        .from(LOGIN)
        .with_ip(ip)
        .form([("username", username), ("password", password)])
        .await
}

/// Application allowing three sign-in tries per minute from one address.
fn strict_ip_limit() -> Application {
    support::configure().with_env("GP247_LOGIN_IP_THROTTLE", "3,1").create()
}

/// Application allowing three sign-in tries per account from all addresses together.
fn strict_account_limit() -> Application {
    support::configure()
        .with_env("GP247_LOGIN_ACCOUNT_THROTTLE", "3,15")
        .create()
}

/// Application allowing eight sign-in tries per minute for one account from one address.
fn generous_limit() -> Application {
    support::configure().with_env("GP247_LOGIN_THROTTLE", "8,1").create()
}

/// The sign-in page is a page of the core crate, open to guests.
#[laravel::test(app = support::create)]
async fn a_guest_sees_the_admin_sign_in_page(app: Application) {
    let page = app.get(LOGIN).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::auth/Login", env!("CARGO_MANIFEST_DIR"));
    page.has("i18n.url")
        .has("app.adminPrefix")
        .equals("auth.user", serde_json::Value::Null);
}

/// The right username and password lead to the dashboard, signed in as that administrator.
#[laravel::test(app = support::create)]
async fn an_administrator_with_the_right_password_reaches_the_dashboard(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", PASSWORD, 1).await;

    sign_in(&app, "owner", PASSWORD, [198, 51, 100, 1])
        .await
        .assert_redirect_to(DASHBOARD)
        .assert_authenticated_as(&admin);

    let page = app.get(DASHBOARD).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::Dashboard", env!("CARGO_MANIFEST_DIR"));
    page.equals("auth.user.username", "owner").missing("auth.user.password");
}

/// A wrong password and an unknown username get the same message, which names neither.
#[laravel::test(app = support::create)]
async fn a_wrong_password_or_unknown_username_gets_the_same_general_message(app: Application) {
    assert_test_database().await;
    administrator("owner", PASSWORD, 1).await;

    sign_in(&app, "owner", "Wrong-password-1", [198, 51, 100, 2])
        .await
        .assert_redirect_back_with_errors(&["username"])
        .assert_invalid_messages(&[("username", "Auth failed")])
        .assert_guest();
    sign_in(&app, "nobody", "Wrong-password-1", [198, 51, 100, 2])
        .await
        .assert_redirect_back_with_errors(&["username"])
        .assert_invalid_messages(&[("username", "Auth failed")])
        .assert_guest();
}

/// A locked account cannot sign in, even with its password, and learns nothing more than a wrong password would.
#[laravel::test(app = support::create)]
async fn a_locked_administrator_cannot_sign_in(app: Application) {
    assert_test_database().await;
    administrator("locked", PASSWORD, 0).await;

    sign_in(&app, "locked", PASSWORD, [198, 51, 100, 3])
        .await
        .assert_redirect_back_with_errors(&["username"])
        .assert_invalid_messages(&[("username", "Auth failed")])
        .assert_guest();
}

/// After five failed tries on one account, the next try is refused even with the right password.
#[laravel::test(app = support::create)]
async fn too_many_failed_tries_block_the_account_even_with_the_right_password(app: Application) {
    assert_test_database().await;
    administrator("owner", PASSWORD, 1).await;
    for _ in 0..5 {
        sign_in(&app, "owner", "Wrong-password-1", [198, 51, 100, 4])
            .await
            .assert_invalid_messages(&[("username", "Auth failed")]);
    }

    sign_in(&app, "owner", PASSWORD, [198, 51, 100, 4])
        .await
        .assert_redirect_back_with_errors(&["username"])
        .assert_invalid_messages(&[("username", "Too many login attempts")])
        .assert_guest();
}

/// The owner's own limit counts, not the five tries a minute of the framework: with eight allowed, the ninth try is the
/// first one refused, in the words of the site, and every try is in the list of failed sign-ins.
#[laravel::test(app = generous_limit)]
async fn a_higher_limit_set_by_the_owner_is_the_one_that_counts(app: Application) {
    assert_test_database().await;
    administrator("owner", PASSWORD, 1).await;
    app.freeze_time();
    for _ in 0..8 {
        sign_in(&app, "owner", "Wrong-password-1", [198, 51, 100, 4])
            .await
            .assert_redirect_back_with_errors(&["username"])
            .assert_invalid_messages(&[("username", "Auth failed")]);
    }

    sign_in(&app, "owner", PASSWORD, [198, 51, 100, 4])
        .await
        .assert_redirect_back_with_errors(&["username"])
        .assert_invalid_messages(&[("username", "Too many login attempts")])
        .assert_guest();
    let reasons: Vec<String> = support::operations::failures()
        .await
        .into_iter()
        .map(|failure| failure.reason)
        .collect();
    assert_eq!(reasons.len(), 9, "{reasons:?}");
    assert_eq!(reasons.last().map(String::as_str), Some("throttled"));
}

/// Within the owner's limit the right password still opens the admin area after more than five typos.
#[laravel::test(app = generous_limit)]
async fn the_right_password_still_works_after_more_than_five_typos(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", PASSWORD, 1).await;
    app.freeze_time();
    for _ in 0..6 {
        sign_in(&app, "owner", "Wrong-password-1", [198, 51, 100, 4])
            .await
            .assert_guest();
    }

    sign_in(&app, "owner", PASSWORD, [198, 51, 100, 4])
        .await
        .assert_redirect_to(DASHBOARD)
        .assert_authenticated_as(&admin);
}

/// Stores the password of `admin` as a hash of an older kind and returns it.
async fn hashed_the_old_way(admin: &AdminUser) -> String {
    let id = admin.id.as_str();
    let old = admin.password.as_str().replacen("$2y$", "$2b$", 1);
    assert_ne!(old, admin.password.as_str());
    db::query!("UPDATE gp247_admin_user SET password = {old} WHERE id = {id}")
        .update()
        .await
        .expect("older hash");
    old
}

/// The password hash stored for `admin`.
async fn stored_hash(admin: &AdminUser) -> String {
    AdminUser::find_or_fail(admin.id.clone())
        .await
        .expect("administrator")
        .password
        .into_string()
}

/// A password hashed the old way is hashed again at the next sign-in, and that sign-in lasts: the session belongs to the
/// new hash.
#[laravel::test(app = support::create)]
async fn a_password_hashed_the_old_way_is_hashed_again_at_sign_in(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", PASSWORD, 1).await;
    hashed_the_old_way(&admin).await;

    let visit = sign_in(&app, "owner", PASSWORD, [198, 51, 100, 6]).await;
    visit.assert_redirect_to(DASHBOARD);

    let hash = stored_hash(&admin).await;
    assert!(hash.starts_with("$2y$") && laravel::hash::check(PASSWORD, &hash).await);
    app.get(DASHBOARD).with_cookies_from(&visit).await.assert_ok();
}

/// A sign-in that is refused stores nothing: neither a wrong password nor a locked account changes the hash.
#[laravel::test(app = support::create)]
async fn a_refused_sign_in_leaves_the_stored_password_alone(app: Application) {
    assert_test_database().await;
    for (username, status, typed) in [("owner", 1, "Wrong-password-1"), ("locked", 0, PASSWORD)] {
        let admin = administrator(username, PASSWORD, status).await;
        let old = hashed_the_old_way(&admin).await;
        sign_in(&app, username, typed, [198, 51, 100, 7]).await.assert_guest();
        assert_eq!(stored_hash(&admin).await, old, "{username}");
    }
}

/// One address trying many accounts is stopped, while the same account still signs in from another address.
#[laravel::test(app = strict_ip_limit)]
async fn one_address_trying_many_accounts_is_blocked_without_locking_others_out(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", PASSWORD, 1).await;
    let attacker = [203, 0, 113, 9];
    for username in ["alpha", "bravo", "charlie"] {
        sign_in(&app, username, "Wrong-password-1", attacker)
            .await
            .assert_guest();
    }

    sign_in(&app, "owner", PASSWORD, attacker)
        .await
        .assert_invalid_messages(&[("username", "Too many login attempts")])
        .assert_guest();
    sign_in(&app, "owner", PASSWORD, [198, 51, 100, 5])
        .await
        .assert_redirect_to(DASHBOARD)
        .assert_authenticated_as(&admin);
}

/// Guessing one account's password from ever-new addresses is stopped once the account's own limit is used up.
#[laravel::test(app = strict_account_limit)]
async fn guessing_from_rotating_addresses_is_stopped_by_the_account_limit(app: Application) {
    assert_test_database().await;
    administrator("owner", PASSWORD, 1).await;
    for last in 1..=3 {
        sign_in(&app, "owner", "Wrong-password-1", [203, 0, 113, last])
            .await
            .assert_invalid_messages(&[("username", "Auth failed")]);
    }

    sign_in(&app, "owner", PASSWORD, [198, 51, 100, 77])
        .await
        .assert_invalid_messages(&[("username", "Too many login attempts")])
        .assert_guest();
}

/// A successful sign-in forgets the account's earlier failures, so later typos start counting again.
#[laravel::test(app = support::create)]
async fn a_successful_sign_in_forgets_the_earlier_failures(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", PASSWORD, 1).await;
    let office = [198, 51, 100, 8];
    for _ in 0..4 {
        sign_in(&app, "owner", "Wrong-password-1", office).await.assert_guest();
    }
    sign_in(&app, "owner", PASSWORD, office)
        .await
        .assert_authenticated_as(&admin);
    for _ in 0..4 {
        sign_in(&app, "owner", "Wrong-password-1", office)
            .await
            .assert_invalid_messages(&[("username", "Auth failed")]);
    }

    sign_in(&app, "owner", PASSWORD, office)
        .await
        .assert_redirect_to(DASHBOARD)
        .assert_authenticated_as(&admin);
}

/// An administrator locked while signed in is signed out at the next click and sent to the sign-in screen.
#[laravel::test(app = support::create)]
async fn an_administrator_locked_while_signed_in_is_signed_out(app: Application) {
    assert_test_database().await;
    let admin = administrator("owner", PASSWORD, 1).await;
    let signed_in = sign_in(&app, "owner", PASSWORD, [198, 51, 100, 9]).await;
    signed_in.assert_authenticated_as(&admin);
    db::query!("UPDATE gp247_admin_user SET status = 0 WHERE username = 'owner'")
        .update()
        .await
        .expect("lock administrator");

    app.get(DASHBOARD)
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to(LOGIN)
        .assert_guest();
}

/// A password with spaces at both ends and HTML characters works exactly as typed, and only as typed.
#[laravel::test(app = support::create)]
async fn a_password_with_spaces_and_html_characters_signs_in_exactly_as_typed(app: Application) {
    assert_test_database().await;
    let typed = "  <b>Tom & \"Jerry\"</b>  ";
    let admin = administrator("spacey", typed, 1).await;

    sign_in(&app, "spacey", typed.trim(), [198, 51, 100, 6])
        .await
        .assert_guest();
    sign_in(&app, "spacey", typed, [198, 51, 100, 6])
        .await
        .assert_redirect_to(DASHBOARD)
        .assert_authenticated_as(&admin);
}

/// A guest opening an admin screen is sent to the sign-in page, and returns there after signing in.
#[laravel::test(app = support::create)]
async fn a_guest_opening_an_admin_screen_is_sent_to_sign_in_first(app: Application) {
    assert_test_database().await;
    administrator("owner", PASSWORD, 1).await;

    let visit = app.get("/gp247_admin/password_policy").await;
    visit.assert_redirect_to(LOGIN);
    app.post(LOGIN)
        .from(LOGIN)
        .with_cookies_from(&visit)
        .form([("username", "owner"), ("password", PASSWORD)])
        .await
        .assert_redirect_to("/gp247_admin/password_policy");
}

/// Signing out ends the session; the admin screens ask for sign-in again.
#[laravel::test(app = support::create)]
async fn signing_out_ends_the_admin_session(app: Application) {
    assert_test_database().await;
    administrator("owner", PASSWORD, 1).await;
    let signed_in = sign_in(&app, "owner", PASSWORD, [198, 51, 100, 8]).await;
    signed_in.assert_redirect_to(DASHBOARD);
    app.get(DASHBOARD).with_cookies_from(&signed_in).await.assert_ok();

    let signed_out = app.post("/gp247_admin/auth/logout").with_cookies_from(&signed_in).await;
    signed_out.assert_redirect_to(LOGIN).assert_guest();
    app.get(DASHBOARD)
        .with_cookies_from(&signed_out)
        .await
        .assert_redirect_to(LOGIN);
    app.get(DASHBOARD)
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to(LOGIN);
}

/// Trying names in another case tells nobody which ones exist, and an administrator signs in whatever case they type.
#[laravel::test(app = support::create)]
async fn the_case_of_a_name_tells_nothing(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let owner = administrator("owner", PASSWORD, 1).await;
    let mut answers = Vec::new();
    for (name, other, ip) in [
        ("owner", "Owner", [203, 0, 113, 31]),
        ("nobody", "Nobody", [203, 0, 113, 32]),
    ] {
        for _ in 0..5 {
            sign_in(&app, name, "wrong", ip).await;
        }
        let page = sign_in(&app, other, "wrong", ip).await;
        answers.push(
            page.session("errors")
                .map(|errors| errors.to_string().replace(|c: char| c.is_ascii_digit(), "")),
        );
    }
    assert_eq!(answers[0], answers[1]);
    sign_in(&app, "OWNER", PASSWORD, [203, 0, 113, 33])
        .await
        .assert_authenticated_as(&owner);
}
