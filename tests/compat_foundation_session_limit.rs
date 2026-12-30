//! Feature-Test: a site keeping its sessions in the database is not filled by somebody who never sends a cookie back —
//! one address starts only so many sessions a minute, everybody still sees the pages, signing in always works, and
//! expired sessions are removed every hour.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-visitor-session-limit
// @aidlc-adr ADR-compat-foundation-visitor-session-limit

use gp247_core::admin_shell::AdminUser;
use gp247_core::system_cli::HealthLevel;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

/// A storefront address without a page: its answer is a page like any other, with a session.
const PAGE: &str = "/no-such-page";
const LOGIN: &str = "/gp247_admin/auth/login";
const PASSWORD: &str = "Correct-Horse-9";

/// The app keeping sessions in the database, with five new ones a minute for an address.
fn create_app() -> Application {
    app::testing::configure()
        .with_env("SESSION_DRIVER", "database")
        .with_env("GP247_SESSIONS_PER_MINUTE", "5")
        .create()
}

/// Sessions stored for the network `ip` starts with.
async fn stored(ip: &str) -> i64 {
    let like = format!("{ip}%");
    db::query!("SELECT COUNT(*) FROM sessions WHERE ip_address LIKE {like}")
        .scalar::<i64>()
        .await
        .expect("count sessions")
        .unwrap_or_default()
}

fn ip(text: &str) -> std::net::IpAddr {
    text.parse().expect("an address")
}

/// Past the limit the page is still shown and nothing more is stored; another address is not concerned, one IPv6 network
/// counts as one visitor, and the next minute starts afresh.
#[laravel::test(app = create_app)]
async fn an_address_starts_only_so_many_sessions_a_minute(app: Application) {
    assert_test_database().await;
    app.freeze_time();
    for _ in 0..12 {
        app.get(PAGE).with_ip(ip("203.0.113.5")).await.assert_not_found();
    }
    assert_eq!(stored("203.0.113.5").await, 5);
    app.get(PAGE).with_ip(ip("203.0.113.6")).await.assert_not_found();
    assert_eq!(stored("203.0.113.6").await, 1);
    for host in 1..=9 {
        app.get(PAGE)
            .with_ip(ip(&format!("2001:db8:7:7::{host}")))
            .await
            .assert_not_found();
    }
    assert_eq!(stored("2001:db8:7:7:").await, 5);
    app.travel(61.seconds());
    app.get(PAGE).with_ip(ip("203.0.113.5")).await.assert_not_found();
    assert_eq!(stored("203.0.113.5").await, 6);
}

/// A visitor who kept their session goes on using it from an address past its limit, and signing in there works.
#[laravel::test(app = create_app)]
async fn known_visitors_and_sign_ins_are_never_turned_away(app: Application) {
    assert_test_database().await;
    app.freeze_time();
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: PASSWORD,
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    let office = ip("203.0.113.8");
    let first = app.get(PAGE).with_ip(office).await;
    for _ in 0..8 {
        app.get(PAGE).with_ip(office).await;
    }
    assert_eq!(stored("203.0.113.8").await, 5);
    app.get(PAGE)
        .with_ip(office)
        .with_cookies_from(&first)
        .await
        .assert_not_found();
    assert_eq!(stored("203.0.113.8").await, 5, "the known session is the one written");

    let signed_in = app
        .post(LOGIN)
        .with_ip(office)
        .from(LOGIN)
        .form([("username", "owner"), ("password", PASSWORD)])
        .await;
    signed_in.assert_authenticated_as(&admin);
    let owned = db::query!("SELECT COUNT(*) FROM sessions WHERE user_id = 'AU-owner'")
        .scalar::<i64>()
        .await
        .expect("count sessions");
    assert_eq!(owned, Some(1));
}

/// Expired sessions are removed by the scheduler, not only by the chance of a visit; those still in use stay.
#[laravel::test(app = create_app)]
async fn expired_sessions_are_removed_every_hour(app: Application) {
    assert_test_database().await;
    app.get(PAGE).with_ip(ip("203.0.113.20")).await;
    app.get(PAGE).with_ip(ip("203.0.113.21")).await;
    db::query!(
        "UPDATE sessions SET last_activity = last_activity - interval '3 hours' WHERE ip_address = '203.0.113.20'"
    )
    .update()
    .await
    .expect("age a session");
    let removed = gp247_core::compat_foundation::application::session_upkeep::remove_expired()
        .await
        .expect("clean");
    assert_eq!(removed, 1);
    assert_eq!((stored("203.0.113.20").await, stored("203.0.113.21").await), (0, 1));
}

/// The doctor says when far more sessions are stored than visitors explain.
#[laravel::test(app = create_app)]
async fn the_doctor_warns_about_a_flood_of_sessions(app: Application) {
    assert_test_database().await;
    use gp247_core::compat_foundation::application::session_upkeep::{assess, count};
    app.get(PAGE).await;
    assert!(count().await.expect("count") >= 1);
    assert_eq!(assess(10).level, HealthLevel::Ok);
    assert_eq!(assess(2_000_000).level, HealthLevel::Warning);
}

/// A shopper signing in from a crowded address keeps the sign-in and the cart, though no visitor starts a session there now.
#[laravel::test(app = create_app)]
async fn a_shopper_signs_in_from_a_crowded_address(app: Application) {
    assert_test_database().await;
    app.freeze_time();
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    let password = laravel::hash::make(PASSWORD).await.expect("hash").into_string();
    db::query!(
        "INSERT INTO gp247_shop_customer (id, email, password, first_name, status, store_id, email_verified_at, created_at, updated_at)
         VALUES ('CUS-CROWD', 'ana@example.com', {password}, 'Ana', 1, '1', LOCALTIMESTAMP(0), LOCALTIMESTAMP(0), LOCALTIMESTAMP(0))"
    )
    .insert()
    .await
    .expect("customer");
    let office = ip("203.0.113.40");
    let first = app.get("/customer/login").with_ip(office).await;
    for _ in 0..8 {
        app.get(PAGE).with_ip(office).await;
    }
    assert_eq!(stored("203.0.113.40").await, 5);
    let signed_in = app
        .post("/customer/login")
        .with_ip(office)
        .with_cookies_from(&first)
        .form([("email", "ana@example.com"), ("password", PASSWORD)])
        .await;
    signed_in.assert_status(303);
    assert_eq!(stored("203.0.113.40").await, 5, "the session moved, it was not lost");
    app.get("/customer/change-password")
        .with_ip(office)
        .with_cookies_from(&signed_in)
        .await
        .assert_ok();
}
