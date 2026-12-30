//! Feature-Test: the copies a test run leaves on the test server are removed afterwards, those in use and those of
//! other checkouts never. Runs against the test server, on databases made for the test under a name of its own.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-test-database-guard

mod support;

use std::fs::File;

use gp247_core::testing::databases::{Cleanup, TestDatabases};
use gp247_core::testing::guarded_database_url;
use laravel::db;
use laravel::db::AssertSqlSafe;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;

/// An application connected to database `name` of the test server, without a copy of its own.
fn connected_to(name: &str) -> Application {
    let url = guarded_database_url(env!("CARGO_MANIFEST_DIR"));
    let (server, _) = url.rsplit_once('/').expect("database name");
    let builder: ApplicationBuilder = Application::configure();
    builder
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("DATABASE_URL", format!("{server}/{name}"))
        .create()
}

/// A database name no other test uses.
fn own_name() -> String {
    format!("scart_test_cleanup_{}", laravel::str::random(10).to_lowercase())
}

/// Creates the empty databases `names`.
async fn create(names: &[String]) {
    connected_to("postgres")
        .scope(async || {
            for name in names {
                // gp247-sql-safe: a name made by this test
                let sql = AssertSqlSafe(format!("CREATE DATABASE \"{name}\""));
                db::default_connection()
                    .expect("server")
                    .query(sql)
                    .statement()
                    .await
                    .expect("database created");
            }
        })
        .await;
}

/// The databases named `names` on the test server.
fn databases(names: &[&str]) -> TestDatabases {
    let names = names.iter().map(ToString::to_string).collect();
    TestDatabases::named(&guarded_database_url(env!("CARGO_MANIFEST_DIR")), names).expect("test databases")
}

/// After a run its copies are gone; the databases of another checkout, whose name only starts the same, stay.
#[tokio::test]
async fn the_copies_of_a_run_are_removed_and_those_of_other_checkouts_stay() {
    let name = own_name();
    let copies = [format!("{name}_1"), format!("{name}_2"), format!("{name}_unit_1")];
    let other = [format!("{name}_other_1")];
    create(&copies).await;
    create(&other).await;

    let own = databases(&[&name]);
    assert_eq!(own.copies().await.expect("list"), copies, "listing removes nothing");
    assert_eq!(own.copies().await.expect("list"), copies);
    let done = own.drop_unused().await.expect("clean up");
    assert_eq!(done, Cleanup::Dropped(copies.to_vec(), Vec::new()));
    assert_eq!(own.copies().await.expect("list"), Vec::<String>::new());

    let others = databases(&[&format!("{name}_other")]);
    assert_eq!(others.copies().await.expect("list"), other);
    others.drop_unused().await.expect("clean up");
}

/// A session of a run whose locks cannot be seen (in a container) keeps its copy; it is never cut off.
#[tokio::test]
async fn a_copy_with_a_connected_session_is_kept() {
    let name = own_name();
    let copies = [format!("{name}_1"), format!("{name}_2")];
    create(&copies).await;
    let own = databases(&[&name]);

    connected_to(&copies[0])
        .scope(async || {
            let alive = db::query!("SELECT 1").scalar::<i32>();
            assert_eq!(alive.await.expect("connected"), Some(1));
            let done = own.drop_unused().await.expect("clean up");
            assert_eq!(done, Cleanup::Dropped(vec![copies[1].clone()], vec![copies[0].clone()]));
            let alive = db::query!("SELECT 1").scalar::<i32>();
            assert_eq!(alive.await.expect("still connected"), Some(1));
            db::default_connection().expect("server").disconnect();
        })
        .await;
    own.drop_unused().await.expect("clean up");
    assert_eq!(own.copies().await.expect("list"), Vec::<String>::new());
}

/// Tests that race requests take turns through one lock for every checkout. While another checkout holds it, only the
/// database of such tests stays; the other copies of the run are removed all the same.
#[tokio::test]
async fn the_racing_tests_of_another_checkout_do_not_keep_the_copies_of_this_one() {
    let name = own_name();
    let copies = [format!("{name}_1"), format!("{name}_2")];
    let racing = [format!("{name}_concurrent")];
    create(&copies).await;
    create(&racing).await;

    let turn = File::create(std::env::temp_dir().join("gp247-scart-test-concurrent.lock")).expect("lock file");
    turn.lock().expect("our turn");
    let done = databases(&[&name]).drop_unused().await.expect("clean up");
    drop(turn);

    connected_to("postgres")
        .scope(async || {
            // gp247-sql-safe: a name made by this test
            let sql = AssertSqlSafe(format!("DROP DATABASE \"{}\"", racing[0]));
            let server = db::default_connection().expect("server");
            server.query(sql).statement().await.expect("it was kept");
        })
        .await;
    assert_eq!(done, Cleanup::Dropped(copies.to_vec(), racing.to_vec()));
}

/// While a test runs, nothing of its checkout is removed: the framework's lock on its copy is seen.
#[laravel::test(app = support::create)]
async fn nothing_is_removed_while_a_test_uses_a_copy(_app: Application) {
    let current = db::query!("SELECT current_database()::text")
        .scalar::<String>()
        .await
        .expect("query")
        .expect("name");
    let (name, _) = current.rsplit_once('_').expect("numbered copy");
    let done = databases(&[name]).drop_unused().await.expect("clean up");
    assert!(matches!(done, Cleanup::InUse(_)), "{done:?}");
    gp247_core::testing::assert_test_database().await;
}
