//! Feature-Test: on the Email & SMTP tab the site owner sends a test mail with the saved settings and sees what became
//! of it, and is warned when the store's mail does not reach anybody. A fake SMTP server on `127.0.0.1` stands in for
//! the real one; nothing leaves the machine.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-mail-test-send
// @aidlc-story US-admin-shell-mail-delivery-warning
// @aidlc-story US-AUI-smtp-secret-queue-guard
// @aidlc-adr ADR-admin-shell-mail-test-and-warning

mod support;

use std::sync::LazyLock;

use gp247_core::admin_shell::AdminUser;
use gp247_core::compat_foundation::application::outbound::{FailureKind, record_failure};
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use laravel::crypt::{Cipher, Encrypter};
use laravel::model::create;
use laravel::testing::prelude::*;
use support::mail::{FakeSmtp, Script, save_setting, use_smtp};

const EMAIL: &str = "/gp247_admin/config/email";
const TEST_MAIL: &str = "/gp247_admin/config/email/test";
const PASSWORD: &str = "s3cr3t-Pa55";
static SECRET_KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));

/// Test application able to store the SMTP password.
fn app() -> Application {
    support::configure()
        .with_env("GP247_SECRET_KEY", SECRET_KEY.as_str())
        .create()
}

/// An administrator holding every permission, with the default translations in place.
async fn administrator() -> AdminUser {
    support::seed_translations().await;
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    support::grant_role(&admin, "administrator").await;
    admin
}

/// Posts a test mail to `to` and returns the page shown after it.
async fn send_test_mail(app: &Application, admin: &AdminUser, to: &str) -> laravel::inertia::AssertablePage {
    app.post(TEST_MAIL)
        .from(EMAIL)
        .acting_as(admin)
        .form([("to", to)])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
}

/// Message of the flashed outcome.
fn outcome_message(page: &laravel::inertia::AssertablePage) -> String {
    page.page().flash["gp247_mail_test"]["message"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The owner sends a test mail; it goes over the store's SMTP account and the tab says so.
#[laravel::test(app = app)]
async fn the_owner_sends_a_test_mail_and_sees_it_went_over_smtp(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let smtp = FakeSmtp::start(Script::default()).await;
    use_smtp(smtp.port(), "shop@example.test", PASSWORD, "").await;

    let page = send_test_mail(&app, &admin, "inbox@example.test").await;
    page.flash("gp247_mail_test.status", "sent");
    assert!(
        outcome_message(&page).contains("inbox@example.test"),
        "{}",
        outcome_message(&page)
    );

    let session = smtp.session().await;
    assert!(session.all("RCPT TO")[0].contains("inbox@example.test"));
    assert!(session.data.contains("test mail"), "{}", session.data);
}

/// When mail is only written to the log, the test mail says nobody received it.
#[laravel::test(app = app)]
async fn a_test_mail_written_only_to_the_log_says_nobody_received_it(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let page = send_test_mail(&app, &admin, "inbox@example.test").await;
    page.flash("gp247_mail_test.status", "logged");
}

/// A failing test mail shows the server's code and answer, never the SMTP password.
#[laravel::test(app = app)]
async fn a_failing_test_mail_shows_the_server_answer_without_the_password(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let smtp = FakeSmtp::start(Script {
        auth_reply: "535 5.7.8 Authentication credentials invalid",
        ..Script::default()
    })
    .await;
    use_smtp(smtp.port(), "shop@example.test", PASSWORD, "").await;

    let page = send_test_mail(&app, &admin, "inbox@example.test").await;
    page.flash("gp247_mail_test.status", "failed");
    let message = outcome_message(&page);
    assert!(
        message.contains("535") && message.contains("Authentication credentials invalid"),
        "{message}"
    );
    assert!(!message.contains(PASSWORD), "{message}");
}

/// A sixth test mail within ten minutes is held back.
#[laravel::test(app = app)]
async fn a_sixth_test_mail_within_ten_minutes_is_held_back(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    for _ in 0..5 {
        send_test_mail(&app, &admin, "inbox@example.test")
            .await
            .flash("gp247_mail_test.status", "logged");
    }
    send_test_mail(&app, &admin, "inbox@example.test")
        .await
        .flash("gp247_mail_test.status", "throttled");
}

/// The recipient must be an e-mail address.
#[laravel::test(app = app)]
async fn the_recipient_of_a_test_mail_must_be_an_email_address(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    app.post(TEST_MAIL)
        .from(EMAIL)
        .acting_as(&admin)
        .form([("to", "not an address")])
        .await
        .assert_redirect_back_with_errors(&["to"]);
}

/// An administrator who may only look at the configuration cannot send a test mail.
#[laravel::test(app = app)]
async fn an_administrator_without_the_configuration_permission_cannot_send_a_test_mail(app: Application) {
    assert_test_database().await;
    let staff = support::staff("clerk").await;
    support::grant_permission(
        &staff,
        "config.view",
        "GET::gp247_admin/config,GET::gp247_admin/config/*",
    )
    .await;
    let smtp = FakeSmtp::start(Script::default()).await;
    use_smtp(smtp.port(), "", "", "").await;

    app.post(TEST_MAIL)
        .from(EMAIL)
        .acting_as(&staff)
        .form([("to", "inbox@example.test")])
        .await
        .assert_forbidden();
    assert!(smtp.sessions().is_empty());
}

/// The tab warns when mail only goes to the log, when SMTP is on without a host, and when the last SMTP mail
/// failed; the page never carries the SMTP password.
#[laravel::test(app = app)]
async fn the_tab_warns_when_mail_does_not_reach_anybody_and_never_shows_the_password(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    save_setting("1", "email_action", "email_action_mode", "1", false).await;

    let page = app.get(EMAIL).acting_as(&admin).await.assert_ok().assert_inertia();
    page.equals("mail.warnings.0.kind", "log_only")
        .has_count("mail.warnings", 1)
        .equals("mail.testUrl", TEST_MAIL)
        .equals("mail.adminEmail", "owner@example.test");

    save_setting("0", "env_mail", "smtp_mode", "1", false).await;
    save_setting("1", "smtp_config", "smtp_password", PASSWORD, true).await;
    app.get(EMAIL)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("mail.warnings.0.kind", "smtp_host_missing")
        .equals("mail.warnings.1.kind", "log_only");

    save_setting("1", "smtp_config", "smtp_host", "127.0.0.1", false).await;
    record_failure(&StoreId::root(), FailureKind::Auth, Some(535)).await;
    let response = app.get(EMAIL).acting_as(&admin).await;
    let body = response.assert_ok().text();
    assert!(!body.contains(PASSWORD), "the SMTP password reached the page");
    response
        .assert_inertia()
        .has_count("mail.warnings", 1)
        .equals("mail.warnings.0.kind", "last_smtp_failure")
        .equals("mail.warnings.0.failure", "auth")
        .equals("mail.warnings.0.code", 535);
}

/// Other configuration forms carry no mail panel.
#[laravel::test(app = app)]
async fn other_configuration_forms_carry_no_mail_panel(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    app.get("/gp247_admin/config/general")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("mail", serde_json::Value::Null);
}
