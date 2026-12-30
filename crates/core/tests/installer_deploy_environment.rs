//! Feature-Test: the owner prepares the server — creates the settings file, checks it before installing, and the doctor
//! points out settings that are not safe for a live site.
// @aidlc-unit installer-deploy
// @aidlc-story US-DEP-006
// @aidlc-story US-DEP-security-production-config
// @aidlc-story US-installer-deploy-single-binary-install
// @aidlc-adr ADR-installer-deploy-generated-environment-secrets

mod support;

use gp247_core::CoreServiceProvider;
use gp247_core::testing::{TEST_ENV, assert_test_database};
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::install::{EMAIL, configured, fingerprint, run, server_folder};

/// Row `name` of `data.checks`.
fn check<'a>(envelope: &'a Value, name: &str) -> &'a Value {
    envelope["data"]["checks"]
        .as_array()
        .and_then(|checks| checks.iter().find(|row| row["name"] == name))
        .unwrap_or_else(|| panic!("no line {name}: {envelope}"))
}

/// A live site with everything wrong: no keys, plain HTTP, debugging on, a cache no other process sees.
///
/// Its database does not answer, because the framework never refreshes a test database under `production`.
fn careless_production() -> Application {
    live_site("production")
        .with_env("APP_KEY", "")
        .with_env("APP_DEBUG", "true")
        .create()
}

/// A live site whose environment name is misspelled.
fn misspelled_environment() -> Application {
    live_site("Production").create()
}

/// The core in the environment `name`, without a database.
fn live_site(name: &str) -> ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
        })
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(TEST_ENV)
        .with_env(
            "DATABASE_URL",
            "postgres://scart_test:unused@127.0.0.1:1/scart_test_unreachable",
        )
        .with_env("APP_BASE_PATH", server_folder().to_string_lossy())
        .with_env("APP_ENV", name)
        .with_env("APP_DEBUG", "false")
        .with_env("APP_URL", "http://shop.example.com")
}

/// `--check` reports and writes nothing, also when everything is fine.
#[laravel::test(app = configured)]
async fn checking_a_ready_server_changes_nothing(app: Application) {
    assert_test_database().await;
    let before = fingerprint().await;
    let envelope = run(&app, &["gp247:install", "--check"]).await;
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(check(&envelope, "database")["status"], "pass");
    assert_eq!(fingerprint().await, before);
}

/// Missing keys, a private cache or a silent database stop the installation of a live site before it starts.
#[laravel::test(app = careless_production)]
async fn a_live_site_is_not_installed_without_keys_and_a_shared_cache(app: Application) {
    for (arguments, code) in [
        (&["gp247:install", "--check"][..], "checks_failed"),
        (
            &["gp247:install", "--force", "--admin-email", EMAIL],
            "database_unreachable",
        ),
    ] {
        let envelope = run(&app, arguments).await;
        assert_eq!(envelope["error"]["code"], code, "{envelope}");
        for name in ["database", "app_key", "secret_key", "app_debug", "cache_store"] {
            assert_eq!(check(&envelope, name)["status"], "fail", "{name}: {envelope}");
        }
        assert_eq!(check(&envelope, "app_url")["status"], "warn");
    }
}

/// The doctor warns about the same settings; only the silent database makes it fail.
#[laravel::test(app = careless_production)]
async fn the_doctor_points_out_unsafe_settings(app: Application) {
    let envelope = run(&app, &["gp247:doctor"]).await;
    assert_eq!(envelope["data"]["summary"]["fail"], 1, "{envelope}");
    for name in ["app_key", "secret_key", "app_url", "app_debug"] {
        assert_eq!(check(&envelope, name)["status"], "warn", "{name}");
    }
}

/// `APP_ENV=Production` is not production; the doctor says so.
#[laravel::test(app = misspelled_environment)]
async fn the_doctor_notices_a_misspelled_environment(app: Application) {
    let envelope = run(&app, &["gp247:doctor"]).await;
    assert_eq!(check(&envelope, "app_env")["status"], "warn");
}

/// A new settings file gets its own random secrets, which are never printed; a file that exists is left alone.
#[laravel::test(app = configured)]
async fn the_settings_file_is_created_once_with_its_own_secrets(app: Application) {
    let folder = server_folder();
    let path = |name: &str| folder.join(name).to_string_lossy().to_string();
    let (first, second) = (path("first.env"), path("second.env"));
    let mut files = Vec::new();
    for file in [&first, &second] {
        let envelope = run(
            &app,
            &["gp247:env-init", "--url", "https://shop.test", "--output", file],
        )
        .await;
        assert_eq!(envelope["ok"], true, "{envelope}");
        let contents = std::fs::read_to_string(file).expect("settings file");
        for key in [
            "APP_KEY",
            "GP247_SECRET_KEY",
            "SCART_DB_PASSWORD",
            "SCART_REDIS_PASSWORD",
        ] {
            let value = contents
                .lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
                .expect(key);
            assert!(value.len() >= 32, "{key}");
            assert!(!envelope.to_string().contains(value), "{key} was printed");
        }
        files.push(contents);
    }
    assert_ne!(files[0], files[1]);

    let refused = run(
        &app,
        &["gp247:env-init", "--url", "https://other.test", "--output", &first],
    )
    .await;
    assert_eq!(refused["error"]["code"], "file_exists");
    let advice = refused["error"]["message"].as_str().expect("message");
    for setting in ["APP_URL", "SCART_SITE_ADDRESS", "MAIL_FROM_ADDRESS"] {
        assert!(advice.contains(setting), "{advice}");
    }
    assert_eq!(std::fs::read_to_string(&first).expect("kept"), files[0]);
}

/// The address the guide shows is nobody's shop: running its command before typing the own domain creates no file.
#[laravel::test(app = configured)]
async fn the_address_of_the_guide_is_not_taken(app: Application) {
    let folder = server_folder();
    let file = folder.join("x.env").to_string_lossy().to_string();
    for url in [
        "https://shop.example.com",
        "https://EXAMPLE.org",
        "http://example.net:8080",
    ] {
        let sample = run(&app, &["gp247:env-init", "--url", url, "--output", &file]).await;
        assert_eq!(sample["error"]["code"], "invalid_input", "{url}");
        assert!(!folder.join("x.env").exists(), "{url}");
    }
    let own = run(
        &app,
        &["gp247:env-init", "--url", "https://my-example.com", "--output", &file],
    )
    .await;
    assert_eq!(own["ok"], true, "{own}");
}

/// An address the site cannot have is refused, and so is a folder that does not exist.
#[laravel::test(app = configured)]
async fn a_wrong_address_or_folder_creates_no_file(app: Application) {
    let folder = server_folder();
    let file = folder.join("x.env").to_string_lossy().to_string();
    let wrong = run(&app, &["gp247:env-init", "--url", "shop.test", "--output", &file]).await;
    assert_eq!(wrong["error"]["code"], "invalid_input");
    assert!(!folder.join("x.env").exists());
    let missing = folder.join("no/such/x.env").to_string_lossy().to_string();
    let failed = run(
        &app,
        &[
            "gp247:env-init",
            "--url",
            "https://shop.test",
            "--target",
            "systemd",
            "--output",
            &missing,
        ],
    )
    .await;
    assert_eq!(failed["error"]["code"], "file_not_written");
}
