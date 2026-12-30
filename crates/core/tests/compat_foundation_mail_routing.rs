//! Feature-Test: which stores send their mail over SMTP — the root store when SMTP is on and a host is saved, a store
//! with an SMTP host of its own over its own account, any other store as the root store does — and the administrator's
//! password reset mail going over the root store's SMTP. A fake SMTP server on `127.0.0.1` stands in for the real one.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-mail-delivery-hardening
// @aidlc-adr ADR-compat-foundation-mail-store-routing

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::compat_foundation::application::outbound::{Route, SMTP_MAILER, route_for};
use gp247_core::compat_foundation::domain::mail_route::DefaultReason;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use laravel::model::create;
use laravel::testing::prelude::*;
use support::mail::{FakeSmtp, Script, save_setting, use_smtp};

const SUB_STORE: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

fn sub_store() -> StoreId {
    StoreId::parse(SUB_STORE).expect("store id")
}

/// Host of the SMTP account a route uses, or the reason it does not use one.
fn host_of(route: &Route) -> Result<String, DefaultReason> {
    match route {
        Route::Smtp(account) => Ok(account.host.clone()),
        Route::Default(reason) => Err(*reason),
    }
}

/// The root store uses SMTP only when SMTP is on and a host is saved; otherwise its mail goes through the default
/// mailer, and the reason says which setting is missing.
#[laravel::test(app = support::create)]
async fn the_root_store_sends_over_smtp_only_when_smtp_is_on_and_a_host_is_saved(_app: Application) {
    assert_test_database().await;
    let root = StoreId::root();
    assert_eq!(
        host_of(&route_for(&root).await.expect("route")),
        Err(DefaultReason::SmtpOff)
    );

    save_setting("1", "smtp_config", "smtp_host", "smtp.example.test", false).await;
    assert_eq!(
        host_of(&route_for(&root).await.expect("route")),
        Err(DefaultReason::SmtpOff)
    );

    save_setting("0", "env_mail", "smtp_mode", "1", false).await;
    let route = route_for(&root).await.expect("route");
    assert_eq!(host_of(&route), Ok("smtp.example.test".into()));
    assert_eq!(route.mailer(), SMTP_MAILER);

    save_setting("1", "smtp_config", "smtp_host", "  ", false).await;
    let route = route_for(&root).await.expect("route");
    assert_eq!(host_of(&route), Err(DefaultReason::HostMissing));
    assert_eq!(route.mailer(), laravel::config().mail.default);
}

/// A store with an SMTP host of its own sends over its own account, even while SMTP is off for the root store.
#[laravel::test(app = support::create)]
async fn a_store_with_its_own_smtp_server_sends_with_its_own_account(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-b", "shop-b.example.test").await;
    save_setting("1", "smtp_config", "smtp_host", "smtp.root.test", false).await;
    save_setting(SUB_STORE, "smtp_config", "smtp_host", "mail.shop-b.test", false).await;
    save_setting(SUB_STORE, "smtp_config", "smtp_user", "shop-b", false).await;

    let Route::Smtp(account) = route_for(&sub_store()).await.expect("route") else {
        panic!("expected the store's own SMTP account");
    };
    assert_eq!(
        (account.host.as_str(), account.user.as_str()),
        ("mail.shop-b.test", "shop-b")
    );
}

/// A store without an SMTP host of its own does what the root store does: the root store's account while SMTP is
/// on, the default mailer while it is off.
#[laravel::test(app = support::create)]
async fn a_store_without_its_own_smtp_server_follows_the_root_store(_app: Application) {
    assert_test_database().await;
    support::insert_store(SUB_STORE, "shop-b", "shop-b.example.test").await;
    save_setting("1", "smtp_config", "smtp_host", "smtp.root.test", false).await;
    assert_eq!(
        host_of(&route_for(&sub_store()).await.expect("route")),
        Err(DefaultReason::SmtpOff)
    );

    save_setting("0", "env_mail", "smtp_mode", "1", false).await;
    assert_eq!(
        host_of(&route_for(&sub_store()).await.expect("route")),
        Ok("smtp.root.test".into())
    );
}

/// The link an administrator asks for to choose a new password goes over the root store's SMTP account.
#[laravel::test(app = support::create)]
async fn the_administrator_password_reset_mail_goes_over_the_smtp_of_the_root_store(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    let smtp = FakeSmtp::start(Script::default()).await;
    use_smtp(smtp.port(), "", "", "").await;

    app.post("/gp247_admin/auth/forgot")
        .from("/gp247_admin/auth/forgot")
        .form([("email", "owner@example.test")])
        .await
        .assert_redirect();

    let session = smtp.session().await;
    assert!(
        session.all("RCPT TO")[0].contains("owner@example.test"),
        "{:?}",
        session.commands
    );
    assert!(session.data.contains("/gp247_admin/auth/reset/"), "{}", session.data);
}
