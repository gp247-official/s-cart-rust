//! Schema helpers shared by the migrations of every GP247 crate (ADR-compat-foundation-postgres-schema-parity).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity
// @aidlc-adr ADR-installer-deploy-destructive-migration-gate

use laravel::db::{AssertSqlSafe, Connection, Transaction};

/// Runs fixed DDL statements one by one inside the migration transaction.
///
/// Parameters: `tx` — migration transaction; `statements` — compile-time SQL (no runtime input).
/// Errors: the first database error; PostgreSQL rolls the whole migration back.
pub async fn apply_statements(tx: &mut Transaction<'_>, statements: &[&'static str]) -> laravel::Result<()> {
    for sql in statements {
        tx.query(*sql).statement().await?;
    }
    Ok(())
}

/// Gives up after 5 seconds when a table is busy; the first line of every migration that changes a table that is in use.
///
/// WHY: while a change waits for its lock, PostgreSQL makes every later query on that table wait behind it, so one long
/// query of a report would stop the whole shop. A migration that gave up changed nothing and can be run again.
///
/// Errors: the database error.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
pub async fn limit_lock_wait(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    Ok(())
}

/// Adds an index to a table that may be in use, without keeping anybody from writing to it meanwhile. For a migration
/// that takes `&Connection`; one that was interrupted can be run again.
///
/// Parameters: `index`, `table` — names without quotes; `columns` — as in `CREATE INDEX`, such as `"created_at" DESC, "id"`.
/// All three are written in the migration, never input.
///
/// WHY an empty table is different: there is nothing to read, so the ordinary way ends at once, and a new site is
/// installed faster. It also works inside a transaction, where PostgreSQL refuses the other way.
///
/// # Errors
///
/// The database error.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
pub async fn add_index(
    db: &Connection,
    index: &'static str,
    table: &'static str,
    columns: &'static str,
) -> laravel::Result<()> {
    let in_use = db
        // gp247-sql-safe: a table name written in a migration.
        .query(AssertSqlSafe(format!(r#"SELECT EXISTS (SELECT 1 FROM "{table}")"#)))
        .scalar::<bool>()
        .await?
        .unwrap_or(true);
    let online = if in_use { "CONCURRENTLY " } else { "" };
    // WHY first: a build that was interrupted leaves an index that is not valid, and its name taken.
    // gp247-sql-safe: an index name written in a migration.
    db.query(AssertSqlSafe(format!(r#"DROP INDEX {online}IF EXISTS "{index}""#)))
        .statement()
        .await?;
    // gp247-sql-safe: names and columns written in a migration.
    db.query(AssertSqlSafe(format!(
        r#"CREATE INDEX {online}"{index}" ON "{table}" ({columns})"#
    )))
    .statement()
    .await?;
    Ok(())
}
