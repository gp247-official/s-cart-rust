//! Feature-Test: what installing relies on really holds on PostgreSQL — a failed data step leaves nothing
//! behind, and only one install runs at a time.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-adr ADR-installer-deploy-in-process-migration-lock
// @aidlc-adr ADR-installer-deploy-install-state-and-idempotency

mod support;

use gp247_core::compat_foundation::infrastructure::translations::seed_languages;
use gp247_core::installer_deploy::application::migrator::{InstallationLock, run_pending_migrations};
use gp247_core::rbac::application::seed::seed_rbac;
use gp247_core::system_cli::application::precondition::InstallProbe;
use gp247_core::testing::assert_test_database;
use laravel::db;
use support::install::empty_database;

/// Advisory locks held on this database.
async fn locks_held() -> i64 {
    db::query!(
        "SELECT COUNT(*)::int8 FROM pg_locks
         WHERE locktype = 'advisory' AND database = (SELECT oid FROM pg_database WHERE datname = current_database())"
    )
    .scalar::<i64>()
    .await
    .expect("locks")
    .unwrap_or_default()
}

/// Number of rows of `table`.
async fn rows(table: &'static str) -> i64 {
    db::table(table).count().await.expect("count") as i64
}

/// When the last data step fails, the rows of the steps before it are gone too.
#[laravel::test(app = support::create)]
async fn a_failed_data_step_leaves_no_row_behind() {
    assert_test_database().await;
    let outcome: laravel::Result<()> = db::transaction(async |_tx| {
        seed_languages().await?;
        seed_rbac("gp247_admin").await?;
        assert!(rows("gp247_languages").await > 0 && rows("gp247_admin_role").await > 0);
        Err(laravel::Error::from(std::io::Error::other("the last step fails")))
    })
    .await;
    assert!(outcome.is_err());
    assert_eq!(rows("gp247_languages").await, 0);
    assert_eq!(rows("gp247_admin_language").await, 0);
    assert_eq!(rows("gp247_admin_role").await, 0);
}

/// The lock taken before the migrations is still held after all of them ran, and free once released.
#[laravel::test(app = support::create)]
async fn the_lock_is_held_through_every_migration() {
    empty_database().await;
    let lock = InstallationLock::acquire()
        .await
        .expect("lock query")
        .expect("free lock");
    assert!(!InstallProbe::installed().await.expect("probe"));
    let ran = run_pending_migrations().await.expect("migrations");
    assert!(
        ran.iter().any(|name| name.contains("create_gp247_admin_store_table")),
        "{ran:?}"
    );
    assert!(InstallProbe::installed().await.expect("probe"));
    assert_eq!(InstallProbe::pending_migrations().await.expect("pending"), 0);
    assert_eq!(locks_held().await, 1);
    lock.release().await;
    assert_eq!(locks_held().await, 0);
}
