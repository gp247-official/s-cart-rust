//! Runtime preconditions of commands: the database answers, the core is installed.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-004
// @aidlc-story US-CLI-003
// @aidlc-adr ADR-system-cli-runtime-precondition-guard
// @aidlc-adr ADR-installer-deploy-install-state-and-idempotency

use std::collections::BTreeSet;
use std::time::Duration;

use laravel::db::{self, Migrations};
// WHY: 0.3.0 moved `Migrations::by_name` into this framework-internal trait and offers no public way to list the
// registered migrations; revisit at each framework upgrade (bolt BR-framework-upgrade).
use laravel_database::db::migrations::MigrationsInternals as _;

use crate::kernel::StoreId;
use crate::system_cli::application::envelope::ErrorCode;

/// Longest wait for the database to answer before a command reports it unreachable.
pub const DATABASE_TIMEOUT: Duration = Duration::from_secs(3);
/// Tables whose presence means the core schema is in place ([`InstallProbe::state`] also asks for the root store).
pub const CORE_TABLES: [&str; 3] = ["gp247_admin_store", "gp247_admin_config", "gp247_admin_user"];

/// How far the installation of this database got.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallState {
    /// The core tables are missing.
    Empty,
    /// The tables are there, the data is not: only `migrate` ran, or an install stopped before its data was saved.
    Prepared,
    /// The root store exists; it is saved together with all the data of a new site.
    Installed,
}

/// What a command needs before its body runs.
///
/// AI-DLC: unit system-cli · story US-CLI-004
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precondition {
    /// Nothing: runs before install and with the database down (`doctor`, `info`, `secret-key`).
    None,
    /// The database answers.
    Database,
    /// The database answers and the core schema is present.
    Installed,
}

/// Why a precondition does not hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmet {
    /// `database_unreachable` or `not_installed`.
    pub code: ErrorCode,
    /// What to do about it.
    pub message: String,
}

/// Checks `precondition`.
///
/// # Errors
///
/// [`Unmet`] with `database_unreachable` or `not_installed`.
///
/// AI-DLC: unit system-cli · story US-CLI-004
pub async fn ensure(precondition: Precondition) -> Result<(), Unmet> {
    if precondition == Precondition::None {
        return Ok(());
    }
    if let Err(reason) = InstallProbe::database().await {
        tracing::warn!(%reason, "database unreachable");
        return Err(unreachable_database());
    }
    if precondition != Precondition::Installed {
        return Ok(());
    }
    match InstallProbe::installed().await {
        Ok(true) => Ok(()),
        Ok(false) => Err(Unmet {
            code: ErrorCode::NOT_INSTALLED,
            message: "There is no site on this database yet; run `gp247:install` first.".into(),
        }),
        Err(error) => {
            // WHY: a schema read that fails (permissions, timeout) is a database problem, not a missing install;
            // telling the owner to run `gp247:install` would send them the wrong way.
            tracing::warn!(error = %format!("{error:#}"), "cannot read the database schema");
            Err(unreachable_database())
        }
    }
}

/// The `database_unreachable` outcome.
fn unreachable_database() -> Unmet {
    Unmet {
        code: ErrorCode::DATABASE_UNREACHABLE,
        message: "The database cannot be reached; check DATABASE_URL and that the server is running.".into(),
    }
}

/// The one place that defines "the database answers" and "the site is installed".
///
/// AI-DLC: unit system-cli · story US-CLI-004
pub struct InstallProbe;

impl InstallProbe {
    /// Runs `SELECT 1` within [`DATABASE_TIMEOUT`].
    ///
    /// # Errors
    ///
    /// A safe one-line reason (no connection string) when the query fails or times out.
    pub async fn database() -> Result<(), String> {
        match laravel::task::timeout(DATABASE_TIMEOUT, db::query!("SELECT 1").scalar::<i32>()).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(error)) => Err(safe_reason(&error)),
            Err(_) => Err(format!("no answer within {} seconds", DATABASE_TIMEOUT.as_secs())),
        }
    }

    /// Whether every table of [`CORE_TABLES`] exists.
    ///
    /// # Errors
    ///
    /// Database failures.
    pub async fn installed() -> laravel::Result<bool> {
        for table in CORE_TABLES {
            if !has_table(table).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// How far the installation got, read from the database.
    ///
    /// # Errors
    ///
    /// Database failures (never a reason to call the site not installed).
    ///
    /// AI-DLC: unit installer-deploy · story US-CLI-003
    pub async fn state() -> laravel::Result<InstallState> {
        if !Self::installed().await? {
            return Ok(InstallState::Empty);
        }
        let root = StoreId::ROOT;
        let store = db::query!("SELECT id FROM gp247_admin_store WHERE id = {root}")
            .scalar::<String>()
            .await?;
        Ok(if store.is_some() {
            InstallState::Installed
        } else {
            InstallState::Prepared
        })
    }

    /// Number of migrations the application registers that the database has not recorded yet.
    ///
    /// # Errors
    ///
    /// Database or container failures.
    pub async fn pending_migrations() -> laravel::Result<usize> {
        Ok(Self::pending_migration_names().await?.len())
    }

    /// Names of the migrations the application registers that the database has not recorded yet, in the order they run.
    ///
    /// # Errors
    ///
    /// Database or container failures.
    ///
    /// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
    pub async fn pending_migration_names() -> laravel::Result<Vec<String>> {
        let migrations = laravel::resolve::<Migrations>().await?;
        let ran: BTreeSet<String> = if has_table("migrations").await? {
            db::table("migrations").pluck("migration").await?.into_iter().collect()
        } else {
            BTreeSet::new()
        };
        Ok(migration_names(&migrations)
            .iter()
            .filter(|name| !ran.contains(**name))
            .map(ToString::to_string)
            .collect())
    }
}

/// Names of every migration the application registers, in the order they run.
pub(crate) fn migration_names(migrations: &Migrations) -> BTreeSet<&'static str> {
    migrations.by_name().into_keys().collect()
}

/// Whether `table` exists on the default connection.
async fn has_table(table: &str) -> laravel::Result<bool> {
    db::default_connection()?.schema().has_table(table).await
}

/// Kind of failure, without the connection string or SQL the error text may carry.
fn safe_reason(error: &laravel::Error) -> String {
    if db::is_lost_connection(error) {
        "connection refused or lost".into()
    } else {
        "query failed (see the application log)".into()
    }
}
