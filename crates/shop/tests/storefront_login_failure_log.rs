//! Feature-Test: failed sign-ins of customers are recorded only when the owner asked for it, without the password and
//! without changing what the visitor is told.
// @aidlc-unit storefront
// @aidlc-story US-admin-shell-login-failure-log
// @aidlc-adr ADR-admin-shell-operation-log-middleware

mod support;

use gp247_core::admin_shell::application::login_failures::save_audiences;
use laravel::db;
use laravel::testing::prelude::*;
use support::customer::{customer, customers_ready, sign_in, signed_in};

/// Group, name typed, account and browser of every recorded failure.
async fn failures() -> Vec<(String, Option<String>, Option<String>, Option<String>)> {
    db::query!("SELECT audience, identity, account_id, user_agent FROM gp247_admin_login_failure ORDER BY id")
        .select_as()
        .await
        .expect("read the failed sign-ins")
}

/// A new site records administrators only.
#[laravel::test(app = support::customer::create)]
async fn failed_sign_ins_of_customers_are_not_recorded_unless_the_owner_asks(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    sign_in(&app, "ana@example.com", "wrong-password")
        .await
        .assert_status(303);
    assert!(failures().await.is_empty());
}

/// Once the group is chosen, a wrong password and an unknown address are recorded, and a successful sign-in is not.
#[laravel::test(app = support::customer::create)]
async fn failed_sign_ins_of_customers_are_recorded_once_the_owner_asks(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    save_audiences(&["customer".to_string()]).await.unwrap().unwrap();
    for email in ["ana@example.com", "nobody@example.com"] {
        app.post("/customer/login")
            .header("user-agent", "Test Browser 1.0")
            .form([("email", email), ("password", "wrong-password")])
            .await
            .assert_status(303)
            .assert_session_missing("_auth.customer");
    }
    signed_in(&app, "ana@example.com").await;
    let browser = Some("Test Browser 1.0".to_string());
    let group = "customer".to_string();
    assert_eq!(
        failures().await,
        [
            (group.clone(), Some("ana@example.com".into()), Some(id), browser.clone()),
            (group, Some("nobody@example.com".into()), None, browser),
        ]
    );
}

/// However often a blocked customer keeps trying, the block is recorded once.
#[laravel::test(app = support::customer::create)]
async fn a_blocked_customer_is_recorded_once(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    save_audiences(&["customer".to_string()]).await.unwrap().unwrap();
    for _ in 0..8 {
        sign_in(&app, "ana@example.com", "wrong-password").await;
    }
    let blocked = db::query!("SELECT count(*) FROM gp247_admin_login_failure WHERE reason = 'throttled'")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(blocked, Some(1));
}
