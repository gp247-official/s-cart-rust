//! Feature-Test: the SMTP server of a store other than the root one must be a public address. A store pointing its own
//! SMTP server at this machine, a private or link-local network or the cloud metadata address cannot send — no
//! connection is opened — nor save it; the root store and the stores following it still use a relay on this machine,
//! and the site owner may let stores use a private relay. A fake SMTP server on `127.0.0.1` stands in for the real one:
//! nothing leaves the machine.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-substore-smtp-network-guard
// @aidlc-adr ADR-compat-foundation-substore-smtp-network-guard

mod support;

use std::collections::BTreeMap;
use std::sync::LazyLock;

use gp247_core::admin_shell::application::config_form::save;
use gp247_core::admin_shell::application::core_config::email_form;
use gp247_core::admin_shell::application::mail_check::{MailTest, MailWarning, warnings_for};
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::domain::config_form::FieldRule;
use gp247_core::compat_foundation::application::outbound::{self, FailureKind, SmtpDeliveryError};
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::testing::prelude::*;
use support::mail::{FakeSmtp, Script, save_setting, use_smtp};

static SECRET_KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));
const PASSWORD: &str = "r3lay-Pa55";
const SUB_STORE: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0W";
/// A name no resolver answers (RFC 6761 `.invalid`).
const UNRESOLVED: &str = "smtp.nowhere.invalid.";

/// Test application able to store the SMTP password; stores other than the root one are kept off private networks.
fn app() -> Application {
    support::configure()
        .with_env("GP247_SECRET_KEY", SECRET_KEY.as_str())
        .create()
}

/// Test application of a site owner who lets every store use a relay on the private network.
fn app_with_private_relays() -> Application {
    support::configure()
        .with_env("GP247_SECRET_KEY", SECRET_KEY.as_str())
        .with_env("GP247_SMTP_SUBSTORE_PRIVATE_NETWORK", "true")
        .create()
}

fn sub_store() -> StoreId {
    StoreId::parse(SUB_STORE).expect("store id")
}

/// A mail of `store`.
async fn send_as(store: &StoreId) -> laravel::Result<()> {
    outbound::to(store, "customer@example.test")
        .await?
        .send(MailTest {
            store: store.clone(),
            subject: "Order 7".into(),
            body: "Thanks.".into(),
        })
        .await
        .map(|_| ())
}

/// Gives the sub-store its own SMTP server `host:port`.
async fn point_sub_store_at(host: &str, port: u16) {
    save_setting(SUB_STORE, "smtp_config", "smtp_host", host, false).await;
    save_setting(SUB_STORE, "smtp_config", "smtp_port", &port.to_string(), false).await;
}

/// Asserts a mail of the sub-store with server `host` is refused as blocked and remembered so.
async fn assert_blocked(host: &str, port: u16) {
    point_sub_store_at(host, port).await;
    let error = send_as(&sub_store()).await.expect_err(host);
    let delivery = error
        .downcast_ref::<SmtpDeliveryError>()
        .unwrap_or_else(|| panic!("{host}: {error}"));
    assert_eq!(delivery.kind, FailureKind::Blocked, "{host}");
    assert_eq!((delivery.code, delivery.reply()), (None, None), "{host}");
    let failure = outbound::last_failure(&sub_store())
        .await
        .expect("cache")
        .unwrap_or_else(|| panic!("{host}: failure remembered"));
    assert_eq!(failure.kind, FailureKind::Blocked, "{host}");
}

/// Stored value of `key` for `store`, if a row exists.
async fn stored(key: &str, store: &str) -> Option<String> {
    db::query!("SELECT value FROM gp247_admin_config WHERE key = {key} AND store_id = {store}")
        .scalar::<String>()
        .await
        .expect("read setting")
}

/// A store whose own SMTP server is this machine — by address or by a name resolving to it — cannot send, and the
/// server is never contacted.
#[laravel::test(app = app)]
async fn a_store_whose_own_smtp_server_is_this_machine_cannot_send_and_the_server_is_never_contacted(
    _app: Application,
) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-c", "shop-c.example.test").await;
    let local = FakeSmtp::start(Script::default()).await;
    for host in ["127.0.0.1", "127.0.0.2", "::1", "[::1]", "localhost", "LOCALHOST"] {
        assert_blocked(host, local.port()).await;
    }
    assert!(local.sessions().is_empty(), "the server on this machine was contacted");
}

/// A store whose own SMTP server is on a private, shared, link-local or reserved network cannot send.
#[laravel::test(app = app)]
async fn a_store_whose_own_smtp_server_is_on_a_private_or_link_local_network_cannot_send(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-c", "shop-c.example.test").await;
    for host in [
        "10.0.0.1",
        "172.16.0.1",
        "192.168.1.1",
        "100.64.0.1",
        "0.0.0.0",
        "fd00::1",
        "fe80::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "64:ff9b::7f00:1",
    ] {
        assert_blocked(host, 587).await;
    }
}

/// A store cannot reach the cloud metadata address over SMTP.
#[laravel::test(app = app)]
async fn a_store_cannot_reach_the_cloud_metadata_address_over_smtp(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-c", "shop-c.example.test").await;
    assert_blocked("169.254.169.254", 80).await;
}

/// The root store still sends through a relay on this machine, unencrypted, with its account.
#[laravel::test(app = app)]
async fn the_root_store_still_sends_through_a_relay_on_this_machine_without_encryption(_app: Application) {
    assert_test_database().await;
    let relay = FakeSmtp::start(Script::default()).await;
    use_smtp(relay.port(), "relay", PASSWORD, "").await;

    send_as(&StoreId::root()).await.expect("mail sent");

    let session = relay.session().await;
    assert!(session.sent("AUTH"), "{:?}", session.commands);
    assert!(!session.sent("STARTTLS"), "{:?}", session.commands);
    assert!(session.data.contains("Subject: Order 7"));
}

/// A store without an SMTP server of its own follows the root store, so it sends through the root store's relay on
/// this machine.
#[laravel::test(app = app)]
async fn a_store_following_the_root_store_sends_through_the_root_relay_on_this_machine(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-c", "shop-c.example.test").await;
    let relay = FakeSmtp::start(Script::default()).await;
    use_smtp(relay.port(), "", "", "").await;

    send_as(&sub_store()).await.expect("mail sent");

    assert_eq!(relay.wait_for(1).await.len(), 1);
}

/// The site owner can let stores use a relay on the private network (here: this machine): such a server is saved, and
/// a name with several addresses reaches the one that answers.
#[laravel::test(app = app_with_private_relays)]
async fn the_site_owner_can_let_stores_use_a_relay_on_the_private_network(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-c", "shop-c.example.test").await;
    let submitted = BTreeMap::from([("smtp_host".to_string(), "10.0.0.25".to_string())]);
    save(&email_form(), &AdminStore::of_many(sub_store()), &submitted, &[])
        .await
        .expect("save")
        .expect("private relay saved");
    assert_eq!(stored("smtp_host", SUB_STORE).await.as_deref(), Some("10.0.0.25"));

    let relay = FakeSmtp::start(Script::default()).await;
    point_sub_store_at("127.0.0.1", relay.port()).await;
    send_as(&sub_store()).await.expect("mail sent by address");
    // WHY: `localhost` names `::1` and `127.0.0.1`; the fake server listens on the latter only, so the mail goes
    // through whichever order the resolver gives.
    point_sub_store_at("localhost", relay.port()).await;
    send_as(&sub_store()).await.expect("mail sent by name");

    assert_eq!(relay.wait_for(2).await.len(), 2);
}

/// Even when the site owner lets stores use private relays, a store can neither save nor reach a link-local or cloud
/// metadata address: no relay lives there, and metadata hands out the machine's credentials.
#[laravel::test(app = app_with_private_relays)]
async fn even_with_private_relays_allowed_a_store_cannot_reach_link_local_or_metadata_addresses(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-c", "shop-c.example.test").await;
    for host in [
        "169.254.169.254",
        "169.254.10.1",
        "fe80::1",
        "::ffff:169.254.169.254",
        "168.63.129.16",
        "fd00:ec2::254",
    ] {
        let submitted = BTreeMap::from([("smtp_host".to_string(), host.to_string())]);
        let problems = save(&email_form(), &AdminStore::of_many(sub_store()), &submitted, &[])
            .await
            .expect("save")
            .expect_err(host);
        assert_eq!(problems[0].rule, FieldRule::InternalNetwork, "{host}");
        assert_blocked(host, 80).await;
    }
}

/// A store's SMTP server name that does not resolve is saved (it may resolve later), and its mail fails as a
/// connection failure without contacting anything.
#[laravel::test(app = app)]
async fn a_server_name_that_does_not_resolve_is_saved_and_its_mail_fails_to_connect(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-c", "shop-c.example.test").await;
    // WHY: an absolute name (final dot) is never completed with the network's DNS suffix, which a home router may answer
    // with its own private address — the guard then rightly refuses it, but the test would depend on the network.
    let submitted = BTreeMap::from([("smtp_host".to_string(), UNRESOLVED.to_string())]);
    save(&email_form(), &AdminStore::of_many(sub_store()), &submitted, &[])
        .await
        .expect("save")
        .expect("unresolved name saved");
    assert_eq!(stored("smtp_host", SUB_STORE).await.as_deref(), Some(UNRESOLVED));

    let error = send_as(&sub_store()).await.expect_err("no server");
    let delivery = error.downcast_ref::<SmtpDeliveryError>().expect("delivery error");
    assert_eq!(delivery.kind, FailureKind::Connect);
    let failure = outbound::last_failure(&sub_store())
        .await
        .expect("cache")
        .expect("failure remembered");
    assert_eq!(failure.kind, FailureKind::Connect);
}

/// Saving an internal SMTP server for a store is refused on the host field, and nothing is saved; a public address
/// is saved.
#[laravel::test(app = app)]
async fn saving_an_internal_smtp_server_for_a_store_is_refused_with_a_clear_message(_app: Application) {
    assert_test_database().await;
    let store = AdminStore::of_many(sub_store());
    for host in ["10.0.0.1", "169.254.169.254", "localhost", "[::1]"] {
        let submitted = BTreeMap::from([
            ("smtp_host".to_string(), host.to_string()),
            ("smtp_user".to_string(), "shop-c".to_string()),
        ]);
        let problems = save(&email_form(), &store, &submitted, &[])
            .await
            .expect("save")
            .expect_err(host);
        assert_eq!(problems.len(), 1, "{host}: {problems:?}");
        assert_eq!(
            (problems[0].key.as_str(), problems[0].rule),
            ("smtp_host", FieldRule::InternalNetwork),
            "{host}"
        );
        assert_eq!(stored("smtp_host", SUB_STORE).await, None, "{host}");
        assert_eq!(stored("smtp_user", SUB_STORE).await, None, "{host}");
    }

    let submitted = BTreeMap::from([("smtp_host".to_string(), "8.8.8.8".to_string())]);
    save(&email_form(), &store, &submitted, &[])
        .await
        .expect("save")
        .expect("public server saved");
    assert_eq!(stored("smtp_host", SUB_STORE).await.as_deref(), Some("8.8.8.8"));
}

/// The root store may save a relay on this machine.
#[laravel::test(app = app)]
async fn the_root_store_may_save_a_relay_on_this_machine(_app: Application) {
    assert_test_database().await;
    let submitted = BTreeMap::from([("smtp_host".to_string(), "127.0.0.1".to_string())]);
    save(&email_form(), &AdminStore::root(), &submitted, &[])
        .await
        .expect("save")
        .expect("relay saved");
    assert_eq!(stored("smtp_host", "1").await.as_deref(), Some("127.0.0.1"));
}

/// The Email & SMTP tab of a store whose mail was blocked warns about it, naming the block.
#[laravel::test(app = app)]
async fn the_email_tab_of_a_blocked_store_warns_that_its_server_is_internal(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-c", "shop-c.example.test").await;
    assert_blocked("10.0.0.1", 587).await;

    let warnings = warnings_for(&sub_store()).await.expect("warnings");

    assert!(
        warnings.iter().any(
            |warning| matches!(warning, MailWarning::LastSmtpFailure(failure) if failure.kind == FailureKind::Blocked)
        ),
        "{warnings:?}"
    );
}
