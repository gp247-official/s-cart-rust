//! Feature-Test: failed and blocked sign-ins of administrators are recorded so the owner can tell somebody guesses
//! passwords, never with the password, and recording them changes nothing for who signs in.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-login-failure-log
// @aidlc-adr ADR-admin-shell-operation-log-middleware

mod support;

use gp247_core::admin_shell::application::login_failures::{WRITE_ERROR_FLAG, record_failed};
use gp247_core::admin_shell::domain::login_failure::{Attempt, MAX_ROWS_PER_MINUTE};
use gp247_core::admin_shell::infrastructure::log_retention::remove_old_rows;
use laravel::cache;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use support::operations::{administrator, break_table, failures};

const LOGIN: &str = "/gp247_admin/auth/login";
const PASSWORD: &str = "Correct-Horse-9";
const WRONG: &str = "Wrong-password-1";

/// Posts the sign-in form.
async fn sign_in(app: &Application, username: &str, password: &str) -> TestResponse {
    app.post(LOGIN)
        .from(LOGIN)
        .with_ip([198, 51, 100, 9])
        .header("user-agent", "Test Browser 1.0")
        .form([("username", username), ("password", password)])
        .await
}

/// A wrong password, an unknown name and a locked account are recorded alike, with the account when there is one.
#[laravel::test(app = support::create)]
async fn failed_sign_ins_are_recorded_without_the_password(app: Application) {
    administrator("owner").await;
    support::staff("locked").await;
    db::query!("UPDATE gp247_admin_user SET status = 0 WHERE username = 'locked'")
        .update()
        .await
        .unwrap();
    for (username, password) in [("owner", WRONG), ("nobody", WRONG), ("locked", PASSWORD)] {
        sign_in(&app, username, password)
            .await
            .assert_invalid_messages(&[("username", "Auth failed")]);
    }
    let failures = failures().await;
    let seen: Vec<_> = failures
        .iter()
        .map(|f| (f.identity.as_deref(), f.account_id.as_deref()))
        .collect();
    assert_eq!(
        seen,
        [
            (Some("owner"), Some("AU-owner")),
            (Some("nobody"), None),
            (Some("locked"), Some("AU-locked"))
        ]
    );
    for failure in &failures {
        assert_eq!((failure.audience.as_str(), failure.channel.as_str()), ("admin", "web"));
        assert_eq!(failure.reason, "invalid_credentials");
        assert_eq!(failure.ip.as_deref(), Some("198.51.100.9"));
        assert_eq!(failure.user_agent.as_deref(), Some("Test Browser 1.0"));
    }
    let shown = format!("{failures:?}");
    assert!(!shown.contains(WRONG) && !shown.contains(PASSWORD));
}

/// Signing in is not a failure.
#[laravel::test(app = support::create)]
async fn a_successful_sign_in_is_not_recorded(app: Application) {
    administrator("owner").await;
    sign_in(&app, "owner", PASSWORD).await.assert_authenticated();
    assert!(failures().await.is_empty());
}

/// However often a blocked client keeps trying, the block is recorded once in the time the limit counts over, though a
/// single attempt is let through every few seconds.
#[laravel::test(app = support::create)]
async fn a_blocked_client_that_keeps_trying_is_recorded_once(app: Application) {
    administrator("owner").await;
    app.freeze_time();
    for _ in 0..9 {
        sign_in(&app, "owner", WRONG).await;
    }
    for _ in 0..3 {
        app.travel(13.seconds());
        sign_in(&app, "owner", WRONG).await;
        sign_in(&app, "owner", WRONG).await;
    }
    let reasons: Vec<String> = failures().await.into_iter().map(|failure| failure.reason).collect();
    assert_eq!(reasons.iter().filter(|reason| *reason == "throttled").count(), 1);
    assert_eq!(
        reasons.iter().filter(|reason| *reason == "invalid_credentials").count(),
        8
    );
}

/// A flood of attempts fills no more than its share of a minute.
#[laravel::test(app = support::create)]
async fn a_flood_of_attempts_is_recorded_up_to_a_limit(app: Application) {
    administrator("owner").await;
    // WHY frozen: the limit grows back with time, a few rows every second.
    app.freeze_time();
    let flood = MAX_ROWS_PER_MINUTE + 5;
    for n in 0..flood {
        let identity = format!("guess{n}");
        record_failed(&Attempt {
            audience: "admin",
            identity: &identity,
            account_id: None,
            ip: "198.51.100.9",
            user_agent: "",
        })
        .await;
    }
    assert_eq!(failures().await.len(), usize::try_from(MAX_ROWS_PER_MINUTE).unwrap());
}

/// When a failure cannot be recorded, the answer is the same and the site remembers that something was missed.
#[laravel::test(app = support::create)]
async fn a_failure_that_cannot_be_recorded_changes_no_answer(app: Application) {
    administrator("owner").await;
    break_table("gp247_admin_login_failure").await;
    sign_in(&app, "owner", WRONG)
        .await
        .assert_redirect_back_with_errors(&["username"])
        .assert_invalid_messages(&[("username", "Auth failed")])
        .assert_guest();
    assert_eq!(cache::get::<bool>(WRITE_ERROR_FLAG).await.unwrap(), Some(true));
    sign_in(&app, "owner", PASSWORD).await.assert_authenticated();
}

/// Rows are removed after thirty days.
#[laravel::test(app = support::create)]
async fn failures_are_kept_for_thirty_days(_app: Application) {
    administrator("owner").await;
    for (identity, days) in [("old", 31), ("recent", 29)] {
        db::query!(
            "INSERT INTO gp247_admin_login_failure (audience, channel, identity, reason, created_at)
             VALUES ('admin', 'web', {identity}, 'throttled', (now() AT TIME ZONE 'UTC') - make_interval(days => {days}))"
        )
        .insert()
        .await
        .unwrap();
    }
    remove_old_rows().await;
    let kept: Vec<_> = failures()
        .await
        .into_iter()
        .filter_map(|failure| failure.identity)
        .collect();
    assert_eq!(kept, ["recent"]);
}
