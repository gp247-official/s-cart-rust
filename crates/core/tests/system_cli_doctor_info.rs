//! Feature-Test: the site owner checks a VPS install with `gp247:doctor` and reads what the binary runs with
//! `gp247:info`; both still answer when the database is down, and checks registered by any crate show up in
//! the doctor's report.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-004
// @aidlc-story US-CLI-doctor-registered-checks
// @aidlc-story US-CLI-doctor-cache-store
// @aidlc-adr ADR-system-cli-health-check-registry
// @aidlc-adr ADR-system-cli-runtime-precondition-guard

mod support;

use std::sync::Arc;

use gp247_core::CoreServiceProvider;
use gp247_core::system_cli::{CheckFuture, HealthCheck, HealthLevel, HealthReport, Precondition, health_checks};
use gp247_core::testing::{TEST_ENV, assert_test_database};
use laravel::config::{Config, Env};
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use serde_json::Value;

/// A database URL on a port nothing listens on: the database is "down".
const UNREACHABLE_DATABASE: &str = "postgres://scart_test:unused@127.0.0.1:1/scart_test_unreachable";

/// The core on a database that cannot be reached (no refresh: there is nothing to refresh).
fn database_down() -> Application {
    Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
        })
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("DATABASE_URL", UNREACHABLE_DATABASE)
        .with_envs(TEST_ENV)
        .create()
}

/// A crate's check reporting a warning with the offending items.
struct WarningCheck;

impl HealthCheck for WarningCheck {
    fn name(&self) -> &'static str {
        "test_orphan_files"
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            Ok(
                HealthReport::new(HealthLevel::Warning, "orphan files")
                    .with_items(vec!["a.jpg".into(), "b.jpg".into()]),
            )
        })
    }
}

/// A crate's check that fails to run.
struct BrokenCheck;

impl HealthCheck for BrokenCheck {
    fn name(&self) -> &'static str {
        "test_broken"
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            Err(laravel::Error::from(std::io::Error::other(
                "probe failed with secret detail",
            )))
        })
    }
}

/// A crate's check reusing the name of a line the doctor always prints.
struct ShadowingCheck;

impl HealthCheck for ShadowingCheck {
    fn name(&self) -> &'static str {
        "database"
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(HealthReport::new(HealthLevel::Critical, "shadowed")) })
    }
}

/// Test provider registering the three checks above, as another crate would.
struct ChecksProvider;

impl ServiceProvider for ChecksProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        health_checks(config)
            .add(Arc::new(WarningCheck))
            .add(Arc::new(BrokenCheck))
            .add(Arc::new(ShadowingCheck));
    }
}

/// Test provider registering a check under a name the core already uses.
struct DuplicateProvider;

impl ServiceProvider for DuplicateProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        health_checks(config).add(Arc::new(DuplicateCacheCheck));
    }
}

/// A second `cache_store` check.
struct DuplicateCacheCheck;

impl HealthCheck for DuplicateCacheCheck {
    fn name(&self) -> &'static str {
        "cache_store"
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(HealthReport::new(HealthLevel::Ok, "duplicate")) })
    }
}

/// The core plus [`ChecksProvider`] on the test database.
fn with_registered_checks() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(ChecksProvider);
        })
        .create()
}

/// The core plus [`DuplicateProvider`] on the test database.
fn with_duplicate_check() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(DuplicateProvider);
        })
        .create()
}

/// The one JSON envelope a `--json` run printed.
fn envelope(output: &str) -> Value {
    let lines: Vec<&str> = output.lines().filter(|line| !line.trim().is_empty()).collect();
    assert_eq!(
        lines.len(),
        1,
        "expected exactly one JSON line on stdout, got: {output}"
    );
    serde_json::from_str(lines[0]).unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {output}"))
}

/// The doctor line named `name`.
fn check<'a>(envelope: &'a Value, name: &str) -> &'a Value {
    let checks = envelope["data"]["checks"].as_array().expect("data.checks");
    let found: Vec<&Value> = checks.iter().filter(|row| row["name"] == name).collect();
    assert_eq!(found.len(), 1, "line {name} must appear exactly once: {checks:?}");
    found[0]
}

/// With the database down, the doctor still answers: the database line fails and names no connection
/// string, checks needing the database are skipped, and checks that need nothing still run.
#[laravel::test(app = database_down)]
async fn the_doctor_reports_a_database_that_is_down_and_skips_what_needs_it(app: Application) {
    let result = app.command_args(["gp247:doctor", "--json"]).await;
    result.assert_exit_code(1);
    let envelope = envelope(result.output());

    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["error"]["code"], "checks_failed");
    let database = check(&envelope, "database");
    assert_eq!(database["status"], "fail");
    let detail = database["detail"].as_str().unwrap_or_default();
    assert!(detail.starts_with("unreachable"), "{detail}");
    assert!(!result.output().contains("unused@") && !result.output().contains("postgres://"));
    assert_eq!(
        check(&envelope, "installed")["detail"],
        "skipped (database unreachable)"
    );
    assert_eq!(
        check(&envelope, "cache_store")["detail"],
        "skipped (database unreachable)"
    );
    assert_eq!(check(&envelope, "app_debug")["status"], "pass");
    assert_eq!(check(&envelope, "binary")["status"], "pass");
}

/// Without `--json` the doctor prints a table and says which lines to fix.
#[laravel::test(app = database_down)]
async fn the_doctor_prints_a_readable_table_for_people(app: Application) {
    app.command("gp247:doctor")
        .await
        .assert_exit_code(1)
        .assert_output_contains("database")
        .assert_output_contains("fail")
        .assert_error_output_contains("fix the lines marked `fail`");
}

/// Checks registered by other crates appear once each; a check that errors is skipped (its error stays in
/// the log), and a check cannot replace a line the doctor always prints.
#[laravel::test(app = with_registered_checks)]
async fn checks_registered_by_other_crates_appear_in_the_doctor_report(app: Application) {
    assert_test_database().await;
    // The site is installed once its root store exists (ADR-installer-deploy-install-state-and-idempotency).
    support::insert_store("1", "root", "localhost").await;
    let result = app.command_args(["gp247:doctor", "--json"]).await;
    let envelope = envelope(result.output());

    let orphans = check(&envelope, "test_orphan_files");
    assert_eq!(orphans["status"], "warn");
    assert_eq!(orphans["items"], serde_json::json!(["a.jpg", "b.jpg"]));
    assert_eq!(check(&envelope, "test_broken")["detail"], "skipped (check failed)");
    assert!(!result.output().contains("secret detail"));
    let database = check(&envelope, "database");
    assert_eq!(
        (database["status"].as_str(), database["detail"].as_str()),
        (Some("pass"), Some("connected"))
    );
    assert_eq!(check(&envelope, "installed")["status"], "pass");
}

/// Two crates registering a check under the same name stop the application at boot, naming the check (the
/// test harness turns the boot failure into a panic carrying the same message).
#[laravel::test(app = with_duplicate_check)]
#[should_panic(expected = "health checks are registered twice: cache_store")]
async fn two_checks_with_the_same_name_stop_the_application(app: Application) {
    app.command("gp247:info").await;
}

/// A per-process cache store is flagged with the setting to change; the test application runs on `memory`.
#[laravel::test(app = support::create)]
async fn a_cache_store_not_shared_between_processes_is_flagged_with_the_fix(app: Application) {
    assert_test_database().await;
    let result = app.command_args(["gp247:doctor", "--json"]).await;
    let envelope = envelope(result.output());

    let cache = check(&envelope, "cache_store");
    assert_eq!(cache["status"], "warn");
    assert!(
        cache["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("CACHE_STORE=database"),
        "{cache}"
    );
}

/// `gp247:info` reports the crate versions, that the core is installed and the drivers in use.
#[laravel::test(app = support::create)]
async fn info_reports_versions_installation_and_drivers(app: Application) {
    assert_test_database().await;
    // The site is installed once its root store exists (ADR-installer-deploy-install-state-and-idempotency).
    support::insert_store("1", "root", "localhost").await;
    let result = app.command_args(["gp247:info", "--json"]).await;
    result.assert_successful();
    let envelope = envelope(result.output());

    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["command"], "gp247:info");
    let data = &envelope["data"];
    assert_eq!(data["versions"]["core"], env!("CARGO_PKG_VERSION"));
    assert_eq!(data["versions"]["shop"], Value::Null);
    assert_eq!(data["installed"], true);
    // WHY: counted through the framework-internal `MigrationsInternals` since 0.3.0; this fails loudly if it changes.
    assert_eq!(data["pending_migrations"], 0);
    assert_eq!(data["drivers"]["cache"], "memory");
    assert_eq!(data["drivers"]["queue"], "sync");
}

/// With the database down, `gp247:info` still answers and says it does not know whether the site is installed.
#[laravel::test(app = database_down)]
async fn info_answers_with_the_database_down(app: Application) {
    let result = app.command_args(["gp247:info", "--json"]).await;
    result.assert_successful();
    let envelope = envelope(result.output());
    assert_eq!(envelope["data"]["installed"], Value::Null);
    assert_eq!(envelope["data"]["pending_migrations"], Value::Null);
}
