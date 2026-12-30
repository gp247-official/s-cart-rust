//! Feature-Test: whoever opens a site before it is installed reads what to do instead of an error page.
// @aidlc-unit installer-deploy
// @aidlc-story US-DEP-not-installed-notice
// @aidlc-adr ADR-installer-deploy-not-installed-gate

use gp247_core::testing::{TEST_ENV, assert_test_database};
use laravel::db;
use laravel::testing::prelude::*;

/// The application with the notice on, as it runs on a server.
fn with_the_notice() -> Application {
    app::testing::configure()
        .with_env("GP247_INSTALL_GATE", "true")
        .create()
}

/// The application with the notice on and a database that does not answer.
fn database_down() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(TEST_ENV)
        .with_env(
            "DATABASE_URL",
            "postgres://scart_test:unused@127.0.0.1:1/scart_test_unreachable",
        )
        .with_env("GP247_INSTALL_GATE", "true")
        .create()
}

/// Drops every table of the test's own copy of the database (rolled back with the test).
async fn empty_database() {
    assert_test_database().await;
    db::query!("DROP SCHEMA public CASCADE")
        .statement()
        .await
        .expect("drop schema");
    db::query!("CREATE SCHEMA public")
        .statement()
        .await
        .expect("create schema");
}

/// Every page of a site without tables answers 503 with the command to run, says when to come back, and gives away
/// nothing about the server.
#[laravel::test(app = with_the_notice)]
async fn every_page_of_a_site_that_is_not_installed_says_how_to_install_it(app: Application) {
    empty_database().await;
    for path in ["/", "/gp247_admin", "/product/anything", "/no/such/page"] {
        let response = app.get(path).await;
        response.assert_status(503);
        response.assert_header("retry-after", "300");
        response.assert_header("cache-control", "no-store");
        response.assert_header("x-robots-tag", "noindex, nofollow");
        response.assert_see("This site is not installed yet");
        response.assert_see("gp247:install");
        let body = response.text();
        for secret in [
            "postgres",
            "scart_test",
            env!("CARGO_MANIFEST_DIR"),
            env!("CARGO_PKG_VERSION"),
        ] {
            assert!(!body.contains(secret), "{path} shows {secret}");
        }
    }
    app.get("/up").await.assert_ok();
}

/// API clients get the same as JSON.
#[laravel::test(app = with_the_notice)]
async fn api_clients_get_the_notice_as_json(app: Application) {
    empty_database().await;
    for response in [
        app.get("/api/anything").await,
        app.get("/").header("accept", "application/json").await,
    ] {
        response.assert_status(503);
        assert_eq!(response.json()["code"], "not_installed");
    }
}

/// A database that was only migrated has no site yet either; the moment the store exists the running server opens.
#[laravel::test(app = with_the_notice)]
async fn the_site_opens_by_itself_once_it_is_installed(app: Application) {
    assert_test_database().await;
    app.get("/").await.assert_status(503);
    db::query!("INSERT INTO gp247_admin_store (id, code, domain, language, currency) VALUES ('1', 'root', 'localhost', 'en', 'USD')")
        .insert()
        .await
        .expect("store");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    app.get("/").await.assert_ok();
    app.get("/install").await.assert_not_found();
}

/// A site whose database is down is not told to install itself again.
#[laravel::test(app = database_down)]
async fn a_lost_database_is_not_reported_as_a_missing_site(app: Application) {
    let response = app.get("/").await;
    assert!(!response.text().contains("not installed"), "{}", response.text());
}
