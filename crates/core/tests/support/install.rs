//! Helpers of the installer Feature-Tests: an empty database, one-line envelopes, fingerprints of every table.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003

use std::collections::BTreeMap;
use std::path::PathBuf;

use gp247_core::installer_deploy::application::migrator::LOCK_KEY;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use serde_json::Value;

/// Keys of a production settings file; made up for the tests.
const KEYS: [(&str, &str); 2] = [
    ("APP_KEY", "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
    (
        "GP247_SECRET_KEY",
        "base64:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=",
    ),
];

/// A new folder holding `public/` and `storage/`, as on a server (in the system's temporary directory).
pub fn server_folder() -> PathBuf {
    let folder = std::env::temp_dir().join("gp247-install-tests").join(format!(
        "{}-{}",
        std::process::id(),
        laravel::str::random(8)
    ));
    for part in ["public", "storage"] {
        std::fs::create_dir_all(folder.join(part)).expect("server folder");
    }
    folder
}

/// The core on a server that is ready to install: keys set, `storage/` writable.
pub fn server() -> ApplicationBuilder {
    super::configure()
        .with_envs(KEYS)
        .with_env("APP_BASE_PATH", server_folder().to_string_lossy())
}

/// Application of [`server`].
pub fn configured() -> Application {
    server().create()
}

/// Email of the administrator the tests install with.
pub const EMAIL: &str = "owner@example.test";

/// Drops every table of the test's own copy of the database (rolled back with the test).
pub async fn empty_database() {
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

/// Number of rows of `table`.
pub async fn rows(table: &'static str) -> u64 {
    db::table(table).count().await.expect("count rows")
}

/// The one text `sql` selects.
pub async fn text(table: &'static str, column: &'static str, key: &'static str, value: &str) -> Option<String> {
    db::table(table)
        .select([column])
        .filter(db::col(key).eq(value))
        .first::<(Option<String>,)>()
        .await
        .expect("read")
        .and_then(|(text,)| text)
}

/// Every table of the database with a digest of all its rows, so any change of any row shows.
pub async fn fingerprint() -> BTreeMap<String, String> {
    let tables: Vec<(String,)> =
        db::query!("SELECT tablename::text FROM pg_catalog.pg_tables WHERE schemaname = 'public' ORDER BY tablename")
            .select_as()
            .await
            .expect("list tables");
    let mut digests = BTreeMap::new();
    for (table,) in tables {
        let sql = format!("SELECT COALESCE(md5(string_agg(t::text, '|' ORDER BY t::text)), '') FROM \"{table}\" t");
        let digest = db::default_connection()
            .expect("connection")
            // gp247-sql-safe: the table name comes from the database's own catalog, in quotes
            .query(db::AssertSqlSafe(sql))
            .scalar::<String>()
            .await
            .expect("digest")
            .unwrap_or_default();
        digests.insert(table, digest);
    }
    digests
}

/// Runs a command and returns the one JSON envelope it printed with its exit status.
pub async fn run(app: &Application, arguments: &[&str]) -> Value {
    let mut arguments: Vec<String> = arguments.iter().map(ToString::to_string).collect();
    arguments.push("--json".into());
    let result = app.command_args(arguments).await;
    let lines: Vec<&str> = result.output().lines().filter(|line| !line.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1, "expected one JSON line, got: {}", result.output());
    let envelope: Value = serde_json::from_str(lines[0]).expect("JSON envelope");
    result.assert_exit_code(u8::from(envelope["ok"] != true));
    envelope
}

/// Installs the site without questions and returns the envelope.
pub async fn install(app: &Application) -> Value {
    let envelope = run(app, &["gp247:install", "--force", "--admin-email", EMAIL]).await;
    assert_eq!(envelope["ok"], true, "{envelope}");
    envelope
}

/// Another process holding the installation lock of this test's database until it is dropped.
///
/// A connection of its own, because a test application has only one outside its transaction.
pub async fn another_install() -> db::Transaction<'static> {
    let database = db::query!("SELECT current_database()::text")
        .scalar::<String>()
        .await
        .expect("database name")
        .expect("database name");
    let url = gp247_core::testing::guarded_database_url(env!("CARGO_MANIFEST_DIR"));
    let (server, _) = url.rsplit_once('/').expect("database in the URL");
    let mut other = db::manager()
        .connect(laravel::config::database::ConnectionConfig::new(format!(
            "{server}/{database}"
        )))
        .expect("second connection")
        .begin()
        .await
        .expect("second process");
    let taken = db::query!(&mut other, "SELECT pg_try_advisory_xact_lock({LOCK_KEY})")
        .scalar::<bool>()
        .await
        .expect("lock");
    assert_eq!(taken, Some(true));
    other
}
