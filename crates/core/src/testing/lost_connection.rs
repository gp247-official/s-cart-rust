//! Losing the database connection in the middle of a write, on purpose.
//!
//! Laravel for Rust (since 0.5) runs a statement again on a new connection when the first one is lost, writes included;
//! inside a transaction it reports the failure instead. A write that must never happen twice therefore belongs in a
//! transaction, and this helper lets a test prove it.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-framework-first

use laravel::db::{self, AssertSqlSafe};

use super::assert_test_database;

/// What came of an action whose first insert lost its connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LostConnection<T> {
    /// What the action answered.
    pub answer: T,
    /// How many times a row was sent to the table: `1` when the write was not repeated.
    pub attempts: i64,
}

/// Runs `action` while the first row inserted into `table` ends its own connection, as a restart of the database would.
///
/// Needs a [`super::guarded_concurrent_application`] held through [`super::ConcurrentDatabase`]: in a test that runs in
/// one transaction, no statement is ever repeated. The trigger fires once in its life and is removed at the end; one
/// left behind by a killed test is removed when the next test takes the database.
///
/// Parameters: `table` — a plain table name; `action` — what to run, which should not panic.
/// Returns: the answer of `action` and how often the row was sent.
/// Panics: outside a test database, for another kind of table name, or when the trigger cannot be set.
pub async fn lose_connection_on_insert<T>(table: &str, action: impl AsyncFnOnce() -> T) -> LostConnection<T> {
    assert_test_database().await;
    assert!(
        !table.is_empty()
            && table
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
        "not a plain table name: {table:?}"
    );
    remove().await;
    // WHY a sequence: unlike a row, it keeps its value when the connection takes the transaction down with it.
    let set = format!(
        "CREATE SEQUENCE gp247_test_lost_connection_attempts;
         CREATE FUNCTION gp247_test_lose_connection() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF nextval('gp247_test_lost_connection_attempts') = 1 THEN
                 PERFORM pg_terminate_backend(pg_backend_pid());
                 PERFORM pg_sleep(5);
             END IF;
             RETURN NEW;
         END $$;
         CREATE TRIGGER gp247_test_lose_connection BEFORE INSERT ON {table}
             FOR EACH ROW EXECUTE FUNCTION gp247_test_lose_connection();"
    );
    db::default_connection()
        .unwrap_or_else(|error| panic!("no database connection: {error}"))
        // gp247-sql-safe: the only variable part is a table name checked `[a-z0-9_]` above.
        .query(AssertSqlSafe(set))
        .unprepared()
        .await
        .unwrap_or_else(|error| panic!("the trigger losing the connection was not set: {error}"));
    let answer = action().await;
    let attempts =
        db::query!("SELECT CASE WHEN is_called THEN last_value ELSE 0 END FROM gp247_test_lost_connection_attempts")
            .scalar::<i64>()
            .await
            .unwrap_or_else(|error| panic!("the attempts were not read: {error}"))
            .unwrap_or_default();
    remove().await;
    LostConnection { answer, attempts }
}

/// Removes the trigger, its function and its counter, if any.
pub(super) async fn remove() {
    db::query!(
        "DROP FUNCTION IF EXISTS gp247_test_lose_connection() CASCADE;
         DROP SEQUENCE IF EXISTS gp247_test_lost_connection_attempts;"
    )
    .unprepared()
    .await
    .unwrap_or_else(|error| panic!("the trigger losing the connection was not removed: {error}"));
}
