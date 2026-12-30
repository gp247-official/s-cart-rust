//! Creates `gp247_admin_extension_log`: every extension operation and every refusal, with its outcome, code and
//! source (`admin` / `cli`) (ADR-plugin-manager-lifecycle-service-and-events, decision 5).
//!
//! Forward-only: there is no down migration (irreversible).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-extension-state-storage
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events

use laravel::db::Transaction;

/// DDL for the table and its index; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_extension_log" (
    "id" bigserial NOT NULL,
    "action" varchar(20) NOT NULL,
    "group" varchar(20) NOT NULL,
    "key" varchar(64) NOT NULL,
    "version" varchar(32),
    "store_id" varchar(36),
    "outcome" varchar(20) NOT NULL,
    "code" varchar(50),
    "detail" text,
    "admin_id" varchar(36),
    "source" varchar(10) NOT NULL,
    "created_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_extension_log_key_created_at_index" ON "gp247_admin_extension_log" ("key", "created_at")"#,
];

/// Creates the table and its index when they are missing.
///
/// # Errors
///
/// Database failures.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
