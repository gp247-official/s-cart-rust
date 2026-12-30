//! Feature-Test: `gp247:doctor` tells the person installing a site when its mail does not reach anybody, and stays
//! quiet when the root store sends over a complete SMTP account. It never connects to a mail server.
// @aidlc-unit system-cli
// @aidlc-story US-system-cli-doctor-mail-delivery
// @aidlc-adr ADR-admin-shell-mail-test-and-warning

mod support;

use gp247_core::testing::assert_test_database;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::mail::save_setting;

/// The `mail_delivery` line of a `--json` doctor run.
async fn mail_line(app: &Application) -> Value {
    let result = app.command_args(["gp247:doctor", "--json"]).await;
    let line = result
        .output()
        .lines()
        .find(|line| !line.trim().is_empty())
        .expect("one JSON line")
        .to_string();
    let envelope: Value = serde_json::from_str(&line).expect("JSON envelope");
    envelope["data"]["checks"]
        .as_array()
        .expect("checks")
        .iter()
        .find(|row| row["name"] == "mail_delivery")
        .cloned()
        .expect("mail_delivery line")
}

/// Mail switched on but only written to the log is a warning naming the store and what to set.
#[laravel::test(app = support::create)]
async fn the_doctor_warns_when_mail_is_only_written_to_the_log(app: Application) {
    assert_test_database().await;
    support::insert_store("1", "root", "localhost").await;
    save_setting("1", "email_action", "email_action_mode", "1", false).await;

    let line = mail_line(&app).await;
    assert_eq!(line["status"], "warn", "{line}");
    let items = line["items"].to_string();
    assert!(
        items.contains("store 1: log_only") && items.contains("MAIL_MAILER"),
        "{items}"
    );
}

/// The root store sending over a complete SMTP account passes, and the account never appears in the report.
#[laravel::test(app = support::create)]
async fn the_doctor_passes_when_the_root_store_sends_over_a_complete_smtp_account(app: Application) {
    assert_test_database().await;
    support::insert_store("1", "root", "localhost").await;
    save_setting("1", "email_action", "email_action_mode", "1", false).await;
    save_setting("0", "env_mail", "smtp_mode", "1", false).await;
    save_setting("1", "smtp_config", "smtp_host", "smtp.example.test", false).await;
    save_setting("1", "smtp_config", "smtp_user", "orders@example.test", false).await;
    save_setting("1", "smtp_config", "smtp_from", "orders@example.test", false).await;

    let line = mail_line(&app).await;
    assert_eq!(line["status"], "pass", "{line}");
    assert!(!line.to_string().contains("orders@example.test"), "{line}");
}

/// Letters that go out with the sender of the sample settings are a warning; one of the shop's own is not.
#[laravel::test(app = support::create)]
async fn the_doctor_warns_when_mail_is_sent_as_the_sample_address(app: Application) {
    assert_test_database().await;
    support::insert_store("1", "root", "localhost").await;
    save_setting("1", "email_action", "email_action_mode", "1", false).await;
    save_setting("0", "env_mail", "smtp_mode", "1", false).await;
    save_setting("1", "smtp_config", "smtp_host", "smtp.example.test", false).await;
    let line = mail_line(&app).await;
    assert_eq!(line["status"], "warn", "{line}");
    assert!(line["items"].to_string().contains("MAIL_FROM_ADDRESS"), "{line}");

    save_setting("1", "smtp_config", "smtp_from", "orders@shop.example.test", false).await;
    let line = mail_line(&app).await;
    assert_eq!(line["status"], "pass", "{line}");
}

/// A store whose mail is on while it follows the root store, whose mail only goes to the log, is reported by name.
#[laravel::test(app = support::create)]
async fn the_doctor_reports_a_store_with_mail_on_that_follows_a_root_store_without_smtp(app: Application) {
    assert_test_database().await;
    let shop_b = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";
    support::insert_store("1", "root", "localhost").await;
    support::insert_store(shop_b, "shop-b", "shop-b.example.test").await;
    save_setting(shop_b, "email_action", "email_action_mode", "1", false).await;

    let line = mail_line(&app).await;
    assert_eq!(line["status"], "warn", "{line}");
    let items = line["items"].to_string();
    assert!(items.contains(&format!("store {shop_b}: log_only")), "{items}");
    assert!(!items.contains("store 1:"), "the root store's own mail is off: {items}");
}

/// A new site has its mail switched off. The doctor does not call that a fault, but says so, and that links which reset a
/// password reach nobody until something is there to send them.
#[laravel::test(app = support::create)]
async fn the_doctor_says_that_a_site_with_mail_switched_off_sends_none(app: Application) {
    assert_test_database().await;
    support::insert_store("1", "root", "localhost").await;
    save_setting("1", "email_action", "email_action_mode", "0", false).await;

    let line = mail_line(&app).await;
    assert_eq!(line["status"], "pass", "{line}");
    let detail = line["detail"].to_string();
    assert!(
        detail.contains("switched off") && detail.contains("password") && detail.contains("reach nobody"),
        "{detail}"
    );

    save_setting("0", "env_mail", "smtp_mode", "1", false).await;
    save_setting("1", "smtp_config", "smtp_host", "smtp.example.test", false).await;
    save_setting("1", "smtp_config", "smtp_from", "orders@shop.example.test", false).await;
    let line = mail_line(&app).await;
    assert_eq!(line["status"], "pass", "{line}");
    let detail = line["detail"].to_string();
    assert!(
        detail.contains("switched off") && !detail.contains("reach nobody"),
        "{detail}"
    );
}
