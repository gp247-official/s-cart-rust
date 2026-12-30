//! Creates `gp247_backup_archive` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_backup_archive" (
    "id" varchar(26) NOT NULL,
    "kind" varchar(20) NOT NULL,
    "reason" varchar(100) NOT NULL,
    "scope" text,
    "status" varchar(20) NOT NULL,
    "consistency" varchar(20),
    "origin" varchar(20) NOT NULL DEFAULT 'site',
    "offsite" varchar(20) NOT NULL DEFAULT 'none',
    "pinned" smallint NOT NULL DEFAULT 0,
    "key_id" varchar(32) NOT NULL,
    "format" smallint NOT NULL DEFAULT 1,
    "size" bigint NOT NULL DEFAULT 0,
    "parts" integer NOT NULL DEFAULT 0,
    "error" varchar(255),
    "created_by" varchar(100),
    "finished_at" timestamp(0) without time zone,
    "verified_at" timestamp(0) without time zone,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_backup_archive_kind_status_index" ON "gp247_backup_archive" ("kind", "status")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_backup_archive_status_index" ON "gp247_backup_archive" ("status")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
