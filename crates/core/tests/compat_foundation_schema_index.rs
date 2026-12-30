//! Feature-Test: an update adds an index to a table while the shop goes on writing to it, and can be run again after it was
//! interrupted; on the empty table of a new site it takes the short way.
// @aidlc-unit compat-foundation
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-adr ADR-installer-deploy-destructive-migration-gate

mod support;

use std::sync::{Arc, Mutex};

use gp247_core::installer_deploy::application::migrator::InstallationLock;
use gp247_core::schema::add_index;
use gp247_core::testing::ConcurrentDatabase;
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

const TABLE: &str = "gp247_test_add_index";
const INDEX: &str = "gp247_test_add_index_note";

/// Removes the table of this test.
async fn remove() {
    db::query!("DROP TABLE IF EXISTS gp247_test_add_index")
        .statement()
        .await
        .expect("the table of this test is removed");
}

/// Whether the index is there and complete.
async fn usable() -> bool {
    db::query!("SELECT indisvalid FROM pg_index WHERE indexrelid = to_regclass('gp247_test_add_index_note')")
        .scalar::<bool>()
        .await
        .expect("index")
        .unwrap_or(false)
}

#[laravel::test(app = support::create_concurrent)]
async fn an_index_is_added_without_stopping_who_writes_to_the_table(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    remove().await;
    db::query!("CREATE TABLE gp247_test_add_index (note text)")
        .statement()
        .await
        .expect("table");
    let ways = Arc::new(Mutex::new(Vec::new()));
    let heard = ways.clone();
    db::listen(move |query| {
        if query.sql.starts_with("CREATE INDEX") {
            heard.lock().expect("ways").push(query.sql.contains("CONCURRENTLY"));
        }
    });
    let database = db::default_connection().expect("connection");

    add_index(&database, INDEX, TABLE, "note").await.expect("empty table");
    assert!(usable().await);
    db::query!("INSERT INTO gp247_test_add_index VALUES ('kept')")
        .insert()
        .await
        .expect("row");
    add_index(&database, INDEX, TABLE, "note")
        .await
        .expect("again, over the one that is there");
    assert!(usable().await);

    assert_eq!(*ways.lock().expect("ways"), [false, true], "online once there are rows");
    remove().await;
}

/// PostgreSQL finishes such an index when nobody looks at older rows any more. The lock an update holds from its first
/// step to its last must not count as somebody who does: the update would wait for itself, without an end.
#[laravel::test(app = support::create_concurrent)]
async fn an_update_does_not_wait_for_its_own_lock(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    remove().await;
    db::query!("CREATE TABLE gp247_test_add_index AS SELECT 'kept' AS note")
        .statement()
        .await
        .expect("table");
    let database = db::default_connection().expect("connection");
    let lock = InstallationLock::acquire().await.expect("asked").expect("free");

    let built = laravel::task::timeout(10.seconds(), add_index(&database, INDEX, TABLE, "note")).await;

    lock.release().await;
    built.expect("in time").expect("built");
    assert!(usable().await);
    remove().await;
}
