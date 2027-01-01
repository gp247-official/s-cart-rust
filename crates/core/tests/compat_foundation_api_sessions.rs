//! Feature-Test: an application signs an administrator in through the API, keeps its session with a refresh token, sees where
//! the administrator is signed in and signs out; a new password or a locked account ends every session.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-token-lifetime
// @aidlc-story US-CMP-api-refresh-token-rotation
// @aidlc-story US-CMP-api-session-management
// @aidlc-story US-CMP-api-admin-password-revokes-sessions
// @aidlc-adr ADR-compat-foundation-api-token-model

#[path = "support/api.rs"]
mod api;
mod support;

use api::{PASSWORD, assert_described, assert_refused, core, data, open_admin_api, sign_in, text, token};
use gp247_core::admin_shell::AdminUser;
use gp247_core::compat_foundation::application::api::sessions::prune;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};

/// Asks who is signed in with `token`.
async fn info(app: &Application, token: &str) -> TestResponse {
    app.get(core("/info"))
        .header("authorization", format!("Bearer {token}"))
        .await
}

/// Exchanges refresh `token`.
async fn renew(app: &Application, token: &str) -> TestResponse {
    app.post(core("/refresh")).json(json!({ "refresh_token": token })).await
}

/// An administrator with the API open.
async fn owner() -> AdminUser {
    open_admin_api().await;
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;
    admin
}

/// The token opens the API and tells who is signed in.
#[laravel::test(app = support::create)]
async fn an_application_signs_an_administrator_in_and_asks_who_it_is(app: Application) {
    owner().await;
    let signed_in = sign_in(&app, "owner", json!({ "device_name": "Stock scanner" })).await;
    assert_eq!(signed_in["token_type"], "Bearer");
    assert_eq!(signed_in["expires_in"], 7 * 24 * 3600);
    assert!(signed_in.get("refresh_token").is_none(), "{signed_in}");
    let answer = info(&app, &text(&signed_in, "access_token")).await;
    answer.assert_ok();
    let who = data(&answer);
    assert_described(&who, "AdminInfo");
    assert_eq!(
        (&who["username"], &who["roles"]),
        (&json!("owner"), &json!(["administrator"]))
    );
    assert!(
        who.get("password").is_none() && who.get("remember_token").is_none(),
        "{who}"
    );
}

/// The database holds no token anybody could use.
#[laravel::test(app = support::create)]
async fn tokens_are_stored_as_digests_only(app: Application) {
    owner().await;
    let signed_in = sign_in(&app, "owner", json!({ "with_refresh": true })).await;
    let stored = db::query!(
        "SELECT (SELECT string_agg(a::text, ' ') FROM gp247_api_access_token a) || ' ' ||
                (SELECT string_agg(r::text, ' ') FROM gp247_api_refresh_token r) || ' ' ||
                (SELECT string_agg(s::text, ' ') FROM gp247_api_session s)"
    )
    .scalar::<String>()
    .await
    .expect("read the rows")
    .expect("rows");
    for name in ["access_token", "refresh_token"] {
        let token = text(&signed_in, name);
        assert!(
            !stored.contains(&token) && !stored.contains(&token[9..]),
            "{name} is readable"
        );
    }
}

/// Seven days by default, thirty when remembered; afterwards the token is worth nothing.
#[laravel::test(app = support::create)]
async fn a_token_ends_when_its_time_is_up(app: Application) {
    owner().await;
    let short = token(&app, "owner").await;
    let long = text(
        &sign_in(&app, "owner", json!({ "remember_me": true })).await,
        "access_token",
    );
    app.travel(8.days());
    assert_refused(&info(&app, &short).await, 401, "unauthenticated");
    info(&app, &long).await.assert_ok();
    app.travel(23.days());
    assert_refused(&info(&app, &long).await, 401, "unauthenticated");
}

/// Renewing gives a new pair and ends the old one; the session does not outlive the end set at the sign-in.
#[laravel::test(app = support::create)]
async fn a_refresh_token_renews_the_session_once(app: Application) {
    owner().await;
    let first = sign_in(&app, "owner", json!({ "with_refresh": true })).await;
    assert_eq!(first["expires_in"], 3600);
    app.travel(2.hours());
    assert_refused(&info(&app, &text(&first, "access_token")).await, 401, "unauthenticated");
    let answer = renew(&app, &text(&first, "refresh_token")).await;
    answer.assert_ok().assert_header("cache-control", "no-store");
    let second = data(&answer);
    assert_eq!(second["session_id"], first["session_id"]);
    assert_eq!(
        second["refresh_expires_at"], first["refresh_expires_at"],
        "renewing extends nothing"
    );
    info(&app, &text(&second, "access_token")).await.assert_ok();
    app.travel(8.days());
    assert_refused(
        &renew(&app, &text(&second, "refresh_token")).await,
        401,
        "refresh_token_invalid",
    );
}

/// Renewing ends the access token it replaces, even one with time left.
#[laravel::test(app = support::create)]
async fn renewing_ends_the_access_token_before_it(app: Application) {
    owner().await;
    let first = sign_in(&app, "owner", json!({ "with_refresh": true })).await;
    renew(&app, &text(&first, "refresh_token")).await.assert_ok();
    assert_refused(&info(&app, &text(&first, "access_token")).await, 401, "unauthenticated");
}

/// Sent twice at once it is a repeated request; later it is a stolen token, and the whole session ends.
#[laravel::test(app = support::create)]
async fn a_refresh_token_used_again_signs_the_session_out(app: Application) {
    owner().await;
    let first = sign_in(&app, "owner", json!({ "with_refresh": true })).await;
    let spent = text(&first, "refresh_token");
    let second = data(&renew(&app, &spent).await);
    assert_refused(&renew(&app, &spent).await, 409, "refresh_in_progress");
    info(&app, &text(&second, "access_token")).await.assert_ok();
    app.travel(11.seconds());
    assert_refused(&renew(&app, &spent).await, 401, "refresh_token_reused");
    assert_refused(
        &info(&app, &text(&second, "access_token")).await,
        401,
        "unauthenticated",
    );
    assert_refused(
        &renew(&app, &text(&second, "refresh_token")).await,
        401,
        "refresh_token_invalid",
    );
}

/// Something else than a refresh token renews nothing.
#[laravel::test(app = support::create)]
async fn only_a_refresh_token_renews(app: Application) {
    owner().await;
    let signed_in = sign_in(&app, "owner", json!({ "with_refresh": true })).await;
    assert_refused(
        &renew(&app, &text(&signed_in, "access_token")).await,
        401,
        "refresh_token_invalid",
    );
    assert_refused(&renew(&app, "made-up").await, 401, "refresh_token_invalid");
    assert_refused(
        &info(&app, &text(&signed_in, "refresh_token")).await,
        401,
        "unauthenticated",
    );
    let nothing = app.post(core("/refresh")).json(json!({})).await;
    assert_refused(&nothing, 422, "validation_failed");
}

/// A locked account is refused at once and gets its session back when it is unlocked: its refresh token was not used up.
#[laravel::test(app = support::create)]
async fn a_locked_account_uses_no_token(app: Application) {
    let admin = owner().await;
    let signed_in = sign_in(&app, "owner", json!({ "with_refresh": true })).await;
    let id = admin.id.as_str();
    db::query!("UPDATE gp247_admin_user SET status = 0 WHERE id = {id}")
        .update()
        .await
        .expect("lock");
    assert_refused(
        &info(&app, &text(&signed_in, "access_token")).await,
        401,
        "unauthenticated",
    );
    assert_refused(
        &renew(&app, &text(&signed_in, "refresh_token")).await,
        401,
        "unauthenticated",
    );
    let refused = app
        .post(core("/login"))
        .json(json!({ "username": "owner", "password": PASSWORD }))
        .await;
    assert_refused(&refused, 401, "unauthenticated");
    db::query!("UPDATE gp247_admin_user SET status = 1 WHERE id = {id}")
        .update()
        .await
        .expect("unlock");
    renew(&app, &text(&signed_in, "refresh_token")).await.assert_ok();
}

/// The list names each place, marks the one asking, and shows no token; one of them is signed out from it.
#[laravel::test(app = support::create)]
async fn an_administrator_sees_and_ends_their_sessions(app: Application) {
    owner().await;
    let phone = sign_in(&app, "owner", json!({ "device_name": "Phone" })).await;
    let till = sign_in(&app, "owner", json!({ "device_name": "Till", "with_refresh": true })).await;
    let (phone_token, till_token) = (text(&phone, "access_token"), text(&till, "access_token"));
    let list = async || {
        let answer = app
            .get(core("/sessions"))
            .header("authorization", format!("Bearer {till_token}"))
            .await;
        answer.assert_ok();
        assert!(!answer.text().contains("gp247_"), "{}", answer.text());
        data(&answer)
    };
    let seen = list().await;
    let of = |name: &str| {
        let sessions = seen.as_array().expect("a list");
        sessions
            .iter()
            .find(|session| session["name"] == name)
            .cloned()
            .expect("listed")
    };
    assert_described(&till, "SessionToken");
    assert_described(&of("Till"), "Session");
    assert_eq!(
        (&of("Till")["current"], &of("Till")["refreshable"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(
        (&of("Phone")["current"], &of("Phone")["refreshable"]),
        (&json!(false), &json!(false))
    );
    let end = async |id: &str| {
        app.delete(core(&format!("/sessions/{id}")))
            .header("authorization", format!("Bearer {till_token}"))
            .await
    };
    end(&text(&phone, "session_id")).await.assert_ok();
    assert_refused(&info(&app, &phone_token).await, 401, "unauthenticated");
    assert_refused(&end(&text(&phone, "session_id")).await, 404, "not_found");
    assert_eq!(list().await.as_array().map(Vec::len), Some(1));
}

/// Nobody ends, or learns of, the session of somebody else.
#[laravel::test(app = support::create)]
async fn the_session_of_somebody_else_is_not_found(app: Application) {
    owner().await;
    support::staff("clerk").await;
    let theirs = sign_in(&app, "owner", json!({})).await;
    let mine = token(&app, "clerk").await;
    let answer = app
        .delete(core(&format!("/sessions/{}", text(&theirs, "session_id"))))
        .header("authorization", format!("Bearer {mine}"))
        .await;
    assert_refused(&answer, 404, "not_found");
    info(&app, &text(&theirs, "access_token")).await.assert_ok();
}

/// Signing out ends both tokens of the session.
#[laravel::test(app = support::create)]
async fn signing_out_ends_both_tokens(app: Application) {
    owner().await;
    let signed_in = sign_in(&app, "owner", json!({ "with_refresh": true })).await;
    let access = text(&signed_in, "access_token");
    let answer = app
        .post(core("/logout"))
        .header("authorization", format!("Bearer {access}"))
        .await;
    answer.assert_ok();
    assert_eq!(data(&answer), json!({ "revoked": true }));
    assert_refused(&info(&app, &access).await, 401, "unauthenticated");
    assert_refused(
        &renew(&app, &text(&signed_in, "refresh_token")).await,
        401,
        "refresh_token_invalid",
    );
}

/// Signs `username` in, runs `change`, and checks that neither token works any more.
async fn password_change_ends_the_session(app: &Application, change: impl AsyncFnOnce()) {
    let before: Value = sign_in(app, "owner", json!({ "with_refresh": true })).await;
    info(app, &text(&before, "access_token")).await.assert_ok();
    change().await;
    assert_refused(&info(app, &text(&before, "access_token")).await, 401, "unauthenticated");
    assert_refused(
        &renew(app, &text(&before, "refresh_token")).await,
        401,
        "refresh_token_invalid",
    );
}

/// Changing one's own password on the admin screen.
#[laravel::test(app = support::create)]
async fn changing_the_own_password_ends_every_session(app: Application) {
    let admin = owner().await;
    password_change_ends_the_session(&app, async || {
        app.post("/gp247_admin/auth/change-password")
            .acting_as(&admin)
            .form([
                ("current_password", PASSWORD),
                ("password", "Another-Horse-9"),
                ("password_confirmation", "Another-Horse-9"),
            ])
            .await
            .assert_redirect();
    })
    .await;
}

/// The command line, for an owner who lost access.
#[laravel::test(app = support::create)]
async fn a_password_set_on_the_server_ends_every_session(app: Application) {
    owner().await;
    password_change_ends_the_session(&app, async || {
        app.command_args(["gp247:admin-password", "owner", "--force", "--json"])
            .await
            .assert_successful();
    })
    .await;
}

/// Any other way the hash changes: another administrator, a mail link, a plugin.
#[laravel::test(app = support::create)]
async fn whatever_changes_the_password_ends_every_session(app: Application) {
    let admin = owner().await;
    password_change_ends_the_session(&app, async || {
        let (id, hash) = (
            admin.id.as_str(),
            laravel::hash::make("Another-Horse-9").await.expect("hash").0,
        );
        db::query!("UPDATE gp247_admin_user SET password = {hash} WHERE id = {id}")
            .update()
            .await
            .expect("store the password");
    })
    .await;
}

/// Ended sessions are removed a week later, with their tokens; live ones stay.
#[laravel::test(app = support::create)]
async fn ended_sessions_are_removed_after_a_week(app: Application) {
    owner().await;
    let ended = token(&app, "owner").await;
    app.post(core("/logout"))
        .header("authorization", format!("Bearer {ended}"))
        .await
        .assert_ok();
    let live = text(
        &sign_in(&app, "owner", json!({ "remember_me": true })).await,
        "access_token",
    );
    assert_eq!(prune().await.expect("prune"), 0);
    app.travel(8.days());
    assert_eq!(prune().await.expect("prune"), 1);
    info(&app, &live).await.assert_ok();
    let left = db::query!("SELECT count(*) FROM gp247_api_access_token")
        .scalar::<i64>()
        .await
        .expect("count");
    assert_eq!(left, Some(1));
}

/// A session whose time is up cannot be signed out any more: it is over.
#[laravel::test(app = support::create)]
async fn a_session_that_is_over_is_not_found(app: Application) {
    owner().await;
    let short = sign_in(&app, "owner", json!({})).await;
    let long = text(
        &sign_in(&app, "owner", json!({ "remember_me": true })).await,
        "access_token",
    );
    app.travel(8.days());
    let answer = app
        .delete(core(&format!("/sessions/{}", text(&short, "session_id"))))
        .header("authorization", format!("Bearer {long}"))
        .await;
    assert_refused(&answer, 404, "not_found");
}

/// An account keeps fifty live sessions, those in use; one that ran out takes nobody's place.
#[laravel::test(app = support::create)]
async fn sessions_do_not_pile_up(app: Application) {
    let admin = owner().await;
    let used = text(&sign_in(&app, "owner", json!({})).await, "access_token");
    let id = admin.id.as_str();
    // Forty-nine like the first, one of them over, and all of them newer.
    db::query!(
        "INSERT INTO gp247_api_session (id, tokenable_type, tokenable_id, audience, name, abilities, refreshable, access_token_id, created_at, updated_at)
         SELECT 'S-' || n, 'admin', {id}, 'admin', 'Scanner', '[]', 0, NULL, s.created_at + n * interval '1 second', s.updated_at
         FROM generate_series(1, 50) n, (SELECT * FROM gp247_api_session LIMIT 1) s"
    )
    .insert()
    .await
    .expect("sessions");
    db::query!(
        "INSERT INTO gp247_api_access_token (session_id, token_hash, owner_mark, expires_at, created_at)
         SELECT 'S-' || n, 'hash-' || n, a.owner_mark, a.expires_at - (CASE WHEN n = 50 THEN interval '30 days' ELSE interval '0' END), a.created_at
         FROM generate_series(1, 50) n, (SELECT * FROM gp247_api_access_token LIMIT 1) a"
    )
    .insert()
    .await
    .expect("tokens");
    db::query!(
        "UPDATE gp247_api_session s SET access_token_id = a.id FROM gp247_api_access_token a
         WHERE a.session_id = s.id AND s.access_token_id IS NULL"
    )
    .update()
    .await
    .expect("join them");
    app.travel(5.minutes());
    info(&app, &used).await.assert_ok();
    let last = text(&sign_in(&app, "owner", json!({})).await, "access_token");
    info(&app, &used).await.assert_ok();
    info(&app, &last).await.assert_ok();
    let ended = db::query!("SELECT id FROM gp247_api_session WHERE revoked_at IS NOT NULL")
        .select_as::<(String,)>()
        .await
        .expect("read");
    assert_eq!(ended, [("S-1".to_owned(),)], "the one unused the longest");
}

/// A session is renewed at most thirty times an hour, and never forgets a token that was exchanged.
#[laravel::test(app = support::create)]
async fn a_stolen_token_cannot_be_renewed_out_of_sight(app: Application) {
    owner().await;
    let stolen = text(
        &sign_in(&app, "owner", json!({ "with_refresh": true })).await,
        "refresh_token",
    );
    let mut token = stolen.clone();
    for _ in 0..30 {
        let renewed = renew(&app, &token).await;
        renewed.assert_ok();
        token = text(&data(&renewed), "refresh_token");
    }
    assert_refused(&renew(&app, &token).await, 429, "too_many_attempts");
    app.travel(61.minutes());
    renew(&app, &token).await.assert_ok();
    assert_refused(&renew(&app, &stolen).await, 401, "refresh_token_reused");
}
