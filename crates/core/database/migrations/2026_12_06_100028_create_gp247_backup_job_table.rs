//! Creates `gp247_backup_job` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_backup_job" (
    "id" bigserial NOT NULL,
    "type" varchar(20) NOT NULL,
    "archive_id" varchar(26),
    "status" varchar(20) NOT NULL,
    "cursor" text,
    "lease_owner" varchar(64),
    "lease_until" timestamp(0) without time zone,
    "attempts" integer NOT NULL DEFAULT 0,
    "error" varchar(255),
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_backup_job_archive_id_index" ON "gp247_backup_job" ("archive_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_backup_job_status_index" ON "gp247_backup_job" ("status")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
