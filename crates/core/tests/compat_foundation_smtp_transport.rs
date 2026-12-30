//! Feature-Test: a store's mail goes over its SMTP account through the `gp247-smtp` transport — right account, Bcc only
//! in the envelope, the SMTP sender replacing the app's, failures reported and remembered, never a password in clear
//! or in an error, and a new account used at the next mail without a restart. A fake SMTP server on `127.0.0.1` stands
//! in for the real one: nothing leaves the machine.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-mail-delivery-hardening
// @aidlc-story US-CMP-worker-runtime-refresh
// @aidlc-adr ADR-compat-foundation-smtp-transport

mod support;

use std::sync::LazyLock;

use gp247_core::admin_shell::application::mail_check::MailTest;
use gp247_core::compat_foundation::application::outbound::{self, FailureKind, MailStore};
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use laravel::crypt::{Cipher, Encrypter};
use laravel::testing::prelude::*;
use support::mail::{FakeSmtp, Script, save_setting, use_smtp};

static SECRET_KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));
const PASSWORD: &str = "s3cr3t-Pa55";

/// Test application able to store the SMTP password.
fn app() -> Application {
    support::configure()
        .with_env("GP247_SECRET_KEY", SECRET_KEY.as_str())
        .create()
}

/// Test application of a site owner who lets stores use a relay on the private network: the fake SMTP servers of
/// these tests listen on this machine, which a store other than the root one may not reach otherwise
/// (ADR-compat-foundation-substore-smtp-network-guard).
fn app_with_private_relays() -> Application {
    support::configure()
        .with_env("GP247_SECRET_KEY", SECRET_KEY.as_str())
        .with_env("GP247_SMTP_SUBSTORE_PRIVATE_NETWORK", "true")
        .create()
}

/// A short mail of the root store.
fn letter() -> MailTest {
    MailTest {
        store: StoreId::root(),
        subject: "Order 42".into(),
        body: "Thanks for your order.".into(),
    }
}

/// Sends `letter()` from the root store to a customer, with a copy and a hidden copy.
async fn send_order_mail() -> laravel::Result<()> {
    outbound::to(&StoreId::root(), "customer@example.test")
        .await?
        .cc("sales@example.test")
        .bcc("audit@example.test")
        .send(letter())
        .await
        .map(|_| ())
}

/// The store's mail reaches its SMTP server with its account; the hidden copy is a recipient of the envelope but not
/// written in the message.
#[laravel::test(app = app)]
async fn a_mail_of_a_store_using_smtp_reaches_its_server_with_its_account_and_bcc_only_in_the_envelope(
    _app: Application,
) {
    assert_test_database().await;
    let smtp = FakeSmtp::start(Script::default()).await;
    use_smtp(smtp.port(), "shop@example.test", PASSWORD, "").await;

    send_order_mail().await.expect("mail sent");

    let session = smtp.session().await;
    assert!(session.sent("AUTH PLAIN"), "{:?}", session.commands);
    let recipients = session.all("RCPT TO");
    for address in ["customer@example.test", "sales@example.test", "audit@example.test"] {
        assert!(recipients.iter().any(|line| line.contains(address)), "{recipients:?}");
    }
    assert!(session.data.contains("Subject: Order 42"), "{}", session.data);
    assert!(
        !session.data.contains("audit@example.test"),
        "Bcc written in the message: {}",
        session.data
    );
    assert!(session.data.contains("Thanks for your order."));
}

/// With an SMTP sender saved, mail leaves from that address under the SMTP name; replies still go where the message
/// said.
#[laravel::test(app = app)]
async fn the_smtp_sender_address_replaces_the_application_sender(_app: Application) {
    assert_test_database().await;
    let smtp = FakeSmtp::start(Script::default()).await;
    use_smtp(smtp.port(), "", "", "").await;
    save_setting("1", "smtp_config", "smtp_from", "noreply@shop-a.example", false).await;
    save_setting("1", "smtp_config", "smtp_name", "Shop A", false).await;

    outbound::to(&StoreId::root(), "customer@example.test")
        .await
        .expect("route")
        .send(letter())
        .await
        .expect("mail sent");

    let session = smtp.session().await;
    assert!(
        session.all("MAIL FROM")[0].contains("noreply@shop-a.example"),
        "{:?}",
        session.commands
    );
    assert!(
        session.data.contains("From: \"Shop A\" <noreply@shop-a.example>"),
        "{}",
        session.data
    );
    assert!(!session.sent("AUTH"), "no account, no AUTH: {:?}", session.commands);
}

/// A recipient the server refuses for good fails the mail with its code, and the failure is remembered until a mail
/// goes through again.
#[laravel::test(app = app)]
async fn a_refused_mail_fails_with_the_server_answer_and_is_remembered_until_a_mail_goes_through(_app: Application) {
    assert_test_database().await;
    let refusing = FakeSmtp::start(Script {
        rcpt_reply: "550 5.1.1 No such user",
        ..Script::default()
    })
    .await;
    use_smtp(refusing.port(), "shop@example.test", PASSWORD, "").await;

    let error = send_order_mail().await.expect_err("refused").to_string();
    assert!(error.contains("SMTP refused") && error.contains("550"), "{error}");
    assert!(!error.contains(PASSWORD), "the password reached the error: {error}");
    let failure = outbound::last_failure(&StoreId::root())
        .await
        .expect("cache")
        .expect("failure remembered");
    assert_eq!((failure.kind, failure.code), (FailureKind::Refused, Some(550)));

    let accepting = FakeSmtp::start(Script::default()).await;
    save_setting("1", "smtp_config", "smtp_port", &accepting.port().to_string(), false).await;
    send_order_mail().await.expect("mail sent");
    assert_eq!(outbound::last_failure(&StoreId::root()).await.expect("cache"), None);
}

/// A server asking to try later fails the mail as temporary; a refused account is reported as such.
#[laravel::test(app = app)]
async fn temporary_and_account_failures_are_told_apart(_app: Application) {
    assert_test_database().await;
    let busy = FakeSmtp::start(Script {
        rcpt_reply: "451 4.3.0 Try again later",
        ..Script::default()
    })
    .await;
    use_smtp(busy.port(), "shop@example.test", PASSWORD, "").await;
    let error = send_order_mail().await.expect_err("temporary").to_string();
    assert!(error.contains("SMTP temporary") && error.contains("451"), "{error}");

    let locked = FakeSmtp::start(Script {
        auth_reply: "535 5.7.8 Authentication credentials invalid",
        ..Script::default()
    })
    .await;
    save_setting("1", "smtp_config", "smtp_port", &locked.port().to_string(), false).await;
    let error = send_order_mail().await.expect_err("auth").to_string();
    assert!(
        error.contains("SMTP auth") && error.contains("535") && !error.contains(PASSWORD),
        "{error}"
    );
    let failure = outbound::last_failure(&StoreId::root())
        .await
        .expect("cache")
        .expect("failure");
    assert_eq!((failure.kind, failure.code), (FailureKind::Auth, Some(535)));
}

/// With TLS chosen and a server offering none, the mail fails before any password is sent.
#[laravel::test(app = app)]
async fn with_tls_chosen_a_server_without_encryption_never_receives_the_password(_app: Application) {
    assert_test_database().await;
    let plain = FakeSmtp::start(Script::default()).await;
    use_smtp(plain.port(), "shop@example.test", PASSWORD, "tls").await;

    let error = send_order_mail().await.expect_err("no TLS").to_string();
    assert!(error.contains("SMTP tls"), "{error}");
    let session = plain.session().await;
    assert!(!session.sent("AUTH"), "AUTH sent in clear: {:?}", session.commands);
    assert!(!session.sent("MAIL FROM"), "{:?}", session.commands);
    let failure = outbound::last_failure(&StoreId::root())
        .await
        .expect("cache")
        .expect("failure");
    assert_eq!(failure.kind, FailureKind::Tls);
}

/// An account changed in the admin is used by the next mail of the same process, without a restart.
#[laravel::test(app = app)]
async fn a_changed_smtp_account_is_used_by_the_next_mail_without_a_restart(_app: Application) {
    assert_test_database().await;
    let first = FakeSmtp::start(Script::default()).await;
    let second = FakeSmtp::start(Script::default()).await;
    use_smtp(first.port(), "shop@example.test", PASSWORD, "").await;
    send_order_mail().await.expect("first mail");

    save_setting("1", "smtp_config", "smtp_port", &second.port().to_string(), false).await;
    save_setting("1", "smtp_config", "smtp_user", "orders@example.test", false).await;
    send_order_mail().await.expect("second mail");

    assert_eq!(first.wait_for(1).await.len(), 1);
    let session = second.session().await;
    let auth = session.all("AUTH PLAIN");
    assert_eq!(auth.len(), 1, "{:?}", session.commands);
    assert!(session.data.contains("Subject: Order 42"));
}

const SUB_STORE: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

/// A mail of a store with an SMTP server of its own goes to that server with that store's account; the root store's
/// server gets nothing.
#[laravel::test(app = app_with_private_relays)]
async fn a_mail_of_a_store_with_its_own_smtp_server_goes_to_that_server_only(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-b", "shop-b.example.test").await;
    let root = FakeSmtp::start(Script::default()).await;
    let own = FakeSmtp::start(Script::default()).await;
    use_smtp(root.port(), "root@example.test", PASSWORD, "").await;
    save_setting(SUB_STORE, "smtp_config", "smtp_host", "127.0.0.1", false).await;
    save_setting(SUB_STORE, "smtp_config", "smtp_port", &own.port().to_string(), false).await;
    save_setting(SUB_STORE, "smtp_config", "smtp_from", "orders@shop-b.example", false).await;
    let store = StoreId::parse(SUB_STORE).expect("store id");

    outbound::to(&store, "customer@example.test")
        .await
        .expect("route")
        .send(MailTest {
            store: store.clone(),
            subject: "Order 7".into(),
            body: "Thanks.".into(),
        })
        .await
        .expect("mail sent");

    let session = own.session().await;
    assert!(
        session.all("MAIL FROM")[0].contains("orders@shop-b.example"),
        "{:?}",
        session.commands
    );
    assert!(
        !session.sent("AUTH"),
        "the store has no account of its own: {:?}",
        session.commands
    );
    assert!(
        root.sessions().is_empty(),
        "the root store's server got the store's mail"
    );
}

/// A store that follows the root store sends with the root store's account, so its failures show on the root store.
#[laravel::test(app = app)]
async fn the_failures_of_a_store_following_the_root_store_are_the_root_store_failures(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-b", "shop-b.example.test").await;
    let refusing = FakeSmtp::start(Script {
        rcpt_reply: "550 5.1.1 No such user",
        ..Script::default()
    })
    .await;
    use_smtp(refusing.port(), "", "", "").await;
    let store = StoreId::parse(SUB_STORE).expect("store id");

    let sent = outbound::to(&store, "customer@example.test")
        .await
        .expect("route")
        .send(MailTest {
            store: store.clone(),
            subject: "Order 7".into(),
            body: "Thanks.".into(),
        })
        .await;

    assert!(sent.is_err());
    let failure = outbound::last_failure(&StoreId::root())
        .await
        .expect("cache")
        .expect("root failure");
    assert_eq!(failure.code, Some(550));
    assert_eq!(outbound::last_failure(&store).await.expect("cache"), None);
}

/// The test mail names its store, and the errors kept by jobs and logs name the failure and code only, never the
/// recipient the server repeated.
#[laravel::test(app = app)]
async fn mails_name_their_store_and_errors_never_carry_the_recipient(_app: Application) {
    assert_test_database().await;
    let email = laravel::mail::render(letter()).expect("render");
    assert_eq!(
        email
            .option::<MailStore>()
            .expect("option")
            .expect("store")
            .store()
            .expect("store id"),
        StoreId::root()
    );

    let refusing = FakeSmtp::start(Script {
        rcpt_reply: "550 5.1.1 <customer@example.test>: Recipient address rejected",
        ..Script::default()
    })
    .await;
    use_smtp(refusing.port(), "", "", "").await;
    let error = send_order_mail().await.expect_err("refused");
    assert_eq!(error.to_string(), "SMTP refused (550)");
    let delivery = error
        .downcast_ref::<outbound::SmtpDeliveryError>()
        .expect("delivery error");
    assert!(
        delivery
            .reply()
            .is_some_and(|reply| reply.contains("Recipient address rejected"))
    );
}
