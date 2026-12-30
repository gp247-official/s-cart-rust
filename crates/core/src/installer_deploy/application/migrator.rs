//! Runs the pending migrations from inside a command, one run at a time per database.
//!
//! The only file that reaches the framework's internal `Migrator` (laravel-rust 0.3.0 has no public way to run
//! migrations from a command); check it at every framework upgrade.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-adr ADR-installer-deploy-in-process-migration-lock

use laravel::db::{self, Migrations, Transaction};
use laravel_database::db::migrations::Migrator;

/// Key of the PostgreSQL advisory lock install and update share (the bytes of `gp247ins`).
pub const LOCK_KEY: i64 = i64::from_be_bytes(*b"gp247ins");

/// The right to change the installation; held until dropped or released.
///
/// The lock lives in a transaction of its own connection, so PostgreSQL frees it when the process dies, and
/// nothing the command writes joins that transaction.
#[must_use = "the lock is released when this value is dropped"]
pub struct InstallationLock(Transaction<'static>);

impl InstallationLock {
    /// Takes the lock, or `None` when another install or update of this database holds it.
    ///
    /// # Errors
    ///
    /// Database failures.
    ///
    /// AI-DLC: unit installer-deploy · story US-CLI-003
    pub async fn acquire() -> laravel::Result<Option<Self>> {
        let mut transaction = db::default_connection()?.outside_transaction().begin().await?;
        let key = LOCK_KEY;
        let taken = db::query!(&mut transaction, "SELECT pg_try_advisory_xact_lock({key})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        // WHY: this connection waits, doing nothing, until the command ends; a server set to close such connections would
        // free the lock in the middle of the migrations.
        // WHY after the lock: until its next statement, the connection keeps the view of the data the `SELECT` had, and an
        // index that is built while the shop is open waits for every older view to go. The update would wait for itself.
        db::query!(&mut transaction, "SET LOCAL idle_in_transaction_session_timeout = 0")
            .statement()
            .await?;
        if taken {
            return Ok(Some(Self(transaction)));
        }
        transaction.rollback().await?;
        Ok(None)
    }

    /// Frees the lock now.
    ///
    /// WHY a failure is only logged: the work is already saved, and reporting it as failed would hide its result (the
    /// administrator's password is shown once). PostgreSQL frees the lock when the connection closes.
    pub async fn release(self) {
        if let Err(error) = self.0.rollback().await {
            tracing::warn!(error = %format!("{error:#}"), "installation lock not released; it ends with the connection");
        }
    }
}

/// A migration that stopped the run; the ones listed in `completed` stay applied.
#[derive(Debug, thiserror::Error)]
#[error("migration `{name}` failed")]
pub struct MigrationFailed {
    /// Migration that failed, or an empty name when the run could not start.
    pub name: String,
    /// Migrations that ran before it.
    pub completed: Vec<String>,
    /// Cause, for the log only.
    pub cause: laravel::Error,
}

/// Runs every pending migration in name order and returns the names that ran.
///
/// # Errors
///
/// [`MigrationFailed`] for the first one that fails.
///
/// AI-DLC: unit installer-deploy · story US-CLI-upgrade-migration-delivery
pub async fn run_pending_migrations() -> Result<Vec<String>, MigrationFailed> {
    let stopped = |started: &[String], cause: laravel::Error| {
        let (name, completed) = started.split_last().map_or_else(
            || (String::new(), Vec::new()),
            |(last, rest)| (last.clone(), rest.to_vec()),
        );
        MigrationFailed { name, completed, cause }
    };
    let migrations = laravel::resolve::<Migrations>().await.map_err(|e| stopped(&[], e))?;
    let connection = db::default_connection().map_err(|e| stopped(&[], e))?;
    let migrator = Migrator {
        connection,
        migrations: &migrations,
    };
    let mut started = Vec::new();
    match migrator.migrate(|name| started.push(name.to_string())).await {
        Ok(_) => Ok(started),
        Err(error) => Err(stopped(&started, error)),
    }
}
