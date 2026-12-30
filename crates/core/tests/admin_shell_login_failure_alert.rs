//! Feature-Test: the owner is warned when the failed sign-ins of the last 24 hours look like somebody guessing
//! passwords.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-login-failure-alert
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

mod support;

use gp247_core::admin_shell::application::login_failures::{WRITE_ERROR_FLAG, save_audiences};
use gp247_core::admin_shell::domain::system_alert::AlertLevel;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use support::alerts::found;

/// Inserts `times` failed sign-ins `hours` hours old.
async fn failures(times: i32, audience: &str, reason: &str, ip: &str, account: Option<&str>, hours: i32) {
    db::query!(
        "INSERT INTO gp247_admin_login_failure (audience, channel, identity, account_id, reason, ip, created_at)
         SELECT {audience}, 'web', {audience} || '-name', {account}, {reason}, {ip},
                (now() AT TIME ZONE 'UTC') - make_interval(hours => {hours}) FROM generate_series(1, {times})"
    )
    .insert()
    .await
    .expect("insert failures");
}

/// Few failures are normal; ten call for attention and fifty mean an attack. Older ones do not count.
#[laravel::test(app = support::create)]
async fn the_alert_grows_with_the_failures_of_the_last_day(_app: Application) {
    assert_test_database().await;
    failures(200, "admin", "invalid_credentials", "198.51.100.1", None, 25).await;
    failures(9, "admin", "invalid_credentials", "198.51.100.1", None, 1).await;
    assert_eq!(found("login_failures").await.level, AlertLevel::Ok);
    failures(1, "admin", "invalid_credentials", "198.51.100.2", None, 23).await;
    assert_eq!(found("login_failures").await.level, AlertLevel::Warning);
    failures(40, "admin", "invalid_credentials", "198.51.100.1", None, 1).await;
    let finding = found("login_failures").await;
    assert_eq!(finding.level, AlertLevel::Critical);
    let params = finding.notice.unwrap().params;
    assert_eq!(
        params,
        [
            ("count".to_string(), "50".to_string()),
            ("ips".to_string(), "2".to_string())
        ]
    );
    assert_eq!(
        finding.items,
        ["198.51.100.1: 49", "198.51.100.2: 1", "\"admin-name\": 50"]
    );
}

/// Five addresses trying a real account are an attack however few their tries.
#[laravel::test(app = support::create)]
async fn many_addresses_on_a_real_account_are_an_attack(_app: Application) {
    assert_test_database().await;
    for n in 1..=4 {
        failures(
            1,
            "admin",
            "invalid_credentials",
            &format!("203.0.113.{n}"),
            Some("AU-owner"),
            1,
        )
        .await;
    }
    failures(1, "admin", "invalid_credentials", "203.0.113.9", None, 1).await;
    assert_eq!(found("login_failures").await.level, AlertLevel::Ok);
    failures(1, "admin", "invalid_credentials", "203.0.113.5", Some("AU-owner"), 1).await;
    assert_eq!(found("login_failures").await.level, AlertLevel::Critical);
}

/// A single block already calls for attention.
#[laravel::test(app = support::create)]
async fn a_block_calls_for_attention(_app: Application) {
    assert_test_database().await;
    failures(1, "admin", "throttled", "198.51.100.1", None, 1).await;
    assert_eq!(found("login_failures").await.level, AlertLevel::Warning);
}

/// Failures of customers are information, and their names stay out of the alert.
#[laravel::test(app = support::create)]
async fn failures_of_customers_are_information_without_names(_app: Application) {
    assert_test_database().await;
    failures(100, "customer", "invalid_credentials", "198.51.100.1", None, 1).await;
    let finding = found("login_failures").await;
    assert_eq!((finding.level, finding.items.len()), (AlertLevel::Info, 0));
}

/// Not recording administrators, or having missed a failure, is worth a warning of its own.
#[laravel::test(app = support::create)]
async fn being_blind_is_a_warning_too(_app: Application) {
    assert_test_database().await;
    laravel::cache::put(WRITE_ERROR_FLAG, true, 24.hours()).await.unwrap();
    let finding = found("login_failures").await;
    assert_eq!(finding.level, AlertLevel::Warning);
    assert!(finding.notice.unwrap().key.ends_with("write_error"));
    save_audiences(&[]).await.unwrap().unwrap();
    let finding = found("login_failures").await;
    assert!(finding.notice.unwrap().key.ends_with("not_recorded"));
}
