//! Feature-Test: the checks of a site's settings point out a site without HTTPS, an undeclared reverse proxy, short
//! administrator passwords and secrets that no longer decrypt.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

mod support;

use gp247_core::admin_shell::application::alert_checks::UNDECLARED_PROXY;
use gp247_core::admin_shell::domain::system_alert::AlertLevel;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::alerts::found;
use support::operations::administrator;

const SERVER_INFO: &str = "/gp247_admin/server_info";

/// A site at an https address.
fn on_https() -> Application {
    support::configure()
        .with_env("APP_URL", "https://shop.example.test")
        .create()
}

/// A site told about its reverse proxy.
fn with_its_proxy() -> Application {
    support::configure()
        .with_env("GP247_TRUSTED_PROXIES", "10.0.0.2")
        .create()
}

/// A site without HTTPS is told so. While it is not live that is information; the rule for a live site is tested beside
/// the code, because the test database only opens for the testing environment.
#[laravel::test(app = support::create)]
async fn a_site_without_https_is_told_so(_app: Application) {
    assert_test_database().await;
    assert_eq!(found("https").await.level, AlertLevel::Info);
}

/// With HTTPS there is nothing to say.
#[laravel::test(app = on_https)]
async fn a_site_on_https_passes(_app: Application) {
    assert_test_database().await;
    assert_eq!(found("https").await.level, AlertLevel::Ok);
}

/// An administrator arriving through a proxy tells that it was forgotten; a clerk or a guest tells nothing.
#[laravel::test(app = support::create)]
async fn a_forgotten_reverse_proxy_is_noticed_from_administrators_only(app: Application) {
    let admin = administrator("owner").await;
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "info", "GET::gp247_admin/server_info").await;
    let through = |path: &str| app.get(path).with_ip([10, 0, 0, 2]).header("via", "1.1 Caddy");
    through(SERVER_INFO).acting_as(&clerk).await.assert_ok();
    through("/gp247_admin/auth/login").await.assert_ok();
    assert_eq!(found("trusted_proxies").await.level, AlertLevel::Ok);
    through(SERVER_INFO).acting_as(&admin).await.assert_ok();
    let finding = found("trusted_proxies").await;
    assert_eq!(
        (finding.level, finding.items),
        (AlertLevel::Warning, vec!["10.0.0.2".to_string()])
    );
}

/// Behind a declared proxy the visitor's own address is known, and an earlier note is taken back.
#[laravel::test(app = with_its_proxy)]
async fn a_declared_reverse_proxy_raises_no_alert(app: Application) {
    let admin = administrator("owner").await;
    laravel::cache::put(UNDECLARED_PROXY, "10.0.0.2", 24.hours())
        .await
        .unwrap();
    app.get(SERVER_INFO)
        .acting_as(&admin)
        .with_ip([10, 0, 0, 2])
        .header("x-forwarded-for", "192.168.1.20")
        .header("via", "1.1 Caddy")
        .await
        .assert_ok();
    assert_eq!(found("trusted_proxies").await.level, AlertLevel::Ok);
}

/// A CDN in front of the declared proxy was forgotten: every visitor behind it would share its address. Somebody
/// reaching the server without it does not take the note back.
#[laravel::test(app = with_its_proxy)]
async fn a_forgotten_cdn_before_the_declared_proxy_is_noticed(app: Application) {
    let admin = administrator("owner").await;
    app.freeze_time();
    let edge = "198.51.100.4";
    app.get(SERVER_INFO)
        .acting_as(&admin)
        .with_ip([10, 0, 0, 2])
        .header("x-forwarded-for", edge)
        .header("cf-connecting-ip", "203.0.113.7")
        .await
        .assert_ok();
    assert_eq!(found("trusted_proxies").await.items, [edge]);
    app.travel(2.minutes());
    app.get(SERVER_INFO)
        .acting_as(&admin)
        .with_ip([203, 0, 113, 9])
        .await
        .assert_ok();
    assert_eq!(found("trusted_proxies").await.level, AlertLevel::Warning);
}

/// The web filter of the administrator's office is no proxy of the site, and must not be offered as one.
#[laravel::test(app = support::create)]
async fn a_web_filter_of_the_office_is_no_proxy_of_the_site(app: Application) {
    let admin = administrator("owner").await;
    app.get(SERVER_INFO)
        .acting_as(&admin)
        .with_ip([203, 0, 113, 9])
        .header("via", "1.1 filter.office.example")
        .await
        .assert_ok();
    assert_eq!(found("trusted_proxies").await.level, AlertLevel::Ok);
}

/// The alert follows the policy the owner saves.
#[laravel::test(app = support::create)]
async fn short_administrator_passwords_are_pointed_out_until_the_policy_changes(app: Application) {
    let admin = administrator("owner").await;
    let save = async |min: u32| {
        app.post("/gp247_admin/password_policy/admin")
            .acting_as(&admin)
            .json(json!({ "min": min.to_string(), "max": "60", "letter": true, "mixedcase": false, "number": true, "symbol": false }))
            .await
            .assert_redirect();
        found("password_policy").await.level
    };
    assert_eq!(save(8).await, AlertLevel::Warning);
    assert_eq!(save(12).await, AlertLevel::Ok);
}

/// A secret sealed with a lost key is named, without its value.
#[laravel::test(app = support::extension_packages::create_with_secret_key)]
async fn a_secret_that_no_longer_decrypts_is_named(_app: Application) {
    assert_test_database().await;
    assert_eq!(found("secret_decryptable").await.level, AlertLevel::Ok);
    db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort)
           VALUES ('', 'smtp', 'smtp_password', 'sealed-with-a-lost-key', 1, '0', 0)"#
    )
    .insert()
    .await
    .unwrap();
    let finding = found("secret_decryptable").await;
    assert_eq!(
        (finding.level, &finding.items),
        (AlertLevel::Critical, &vec!["smtp_password".to_string()])
    );
    assert!(!format!("{finding:?}").contains("sealed-with-a-lost-key"));
}
