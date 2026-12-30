//! Feature-Test: on a correctly configured S-Cart install (shared `database` cache store, writable storage,
//! migrated database) the doctor finds nothing blocking, flags a cache table that needs pruning, and the
//! app-level commands report their result as JSON.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-004
// @aidlc-story US-CLI-doctor-cache-store
// @aidlc-story US-CLI-005
// @aidlc-adr ADR-system-cli-health-check-registry
// @aidlc-adr ADR-system-cli-command-output-envelope

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::Value;

/// The app on the guarded test database with the cache shared through the database, as on a VPS.
fn database_cache() -> Application {
    app::testing::configure().with_env("CACHE_STORE", "database").create()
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
    envelope["data"]["checks"]
        .as_array()
        .and_then(|checks| checks.iter().find(|row| row["name"] == name))
        .unwrap_or_else(|| panic!("no doctor line {name}: {envelope}"))
}

/// A healthy install passes the doctor: exit 0, nothing failing, the cache store counted in the database.
#[laravel::test(app = database_cache)]
async fn a_healthy_install_passes_the_doctor(app: Application) {
    assert_test_database().await;
    // The site is installed once its root store exists (ADR-installer-deploy-install-state-and-idempotency).
    db::query!("INSERT INTO gp247_admin_store (id, code, language, currency) VALUES ('1', 'root', 'en', 'USD')")
        .insert()
        .await
        .expect("root store");
    let result = app.command_args(["gp247:doctor", "--json"]).await;
    let envelope = envelope(result.output());
    result.assert_successful();

    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["data"]["summary"]["fail"], 0);
    for name in ["binary", "storage_writable", "database", "installed"] {
        assert_eq!(check(&envelope, name)["status"], "pass", "{name}: {envelope}");
    }
    let cache = check(&envelope, "cache_store");
    assert_eq!(cache["status"], "pass");
    assert!(
        cache["detail"].as_str().unwrap_or_default().contains("expired rows"),
        "{cache}"
    );
}

/// More than ten thousand expired cache rows produce a warning that says how to prune them.
#[laravel::test(app = database_cache)]
async fn a_cache_table_full_of_expired_rows_is_flagged(app: Application) {
    assert_test_database().await;
    db::query!(
        "INSERT INTO cache (key, value, expiration)
         SELECT 'gp247-test-' || n, 'x', now() - interval '1 hour' FROM generate_series(1, 10001) AS n"
    )
    .statement()
    .await
    .expect("insert expired cache rows inside the test transaction");

    let result = app.command_args(["gp247:doctor", "--json"]).await;
    let envelope = envelope(result.output());
    let cache = check(&envelope, "cache_store");
    assert_eq!(cache["status"], "warn", "{cache}");
    assert!(
        cache["detail"].as_str().unwrap_or_default().contains("cache:prune"),
        "{cache}"
    );
    result.assert_successful();
}

/// The schema report and the currency seed answer with data a script can read.
#[laravel::test]
async fn schema_report_and_currency_seed_report_json(app: Application) {
    assert_test_database().await;

    let schema = app.command_args(["gp247:schema-report", "--json"]).await;
    schema.assert_successful();
    let schema = envelope(schema.output());
    assert_eq!(schema["command"], "gp247:schema-report");
    assert_eq!(schema["data"]["differences"], serde_json::json!([]));

    let seed = app.command_args(["gp247:seed-currencies", "--json"]).await;
    seed.assert_successful();
    let seed = envelope(seed.output());
    assert_eq!(seed["command"], "gp247:seed-currencies");
    assert!(seed["data"]["added"].is_u64(), "{seed}");
}
