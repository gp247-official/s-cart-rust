//! Creates `gp247_personal_data_export` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_personal_data_export" (
    "id" varchar(26) NOT NULL,
    "request_id" varchar(26),
    "customer_id" varchar(64),
    "job_id" varchar(26),
    "audience" varchar(10) NOT NULL DEFAULT 'customer',
    "status" varchar(20) NOT NULL,
    "downloads" smallint NOT NULL DEFAULT 0,
    "file_size" bigint,
    "token_hash" char(64),
    "token_owner" varchar(80),
    "created_at" timestamp(0) without time zone,
    "ready_at" timestamp(0) without time zone,
    "expires_at" timestamp(0) without time zone,
    "downloaded_at" timestamp(0) without time zone,
    "cleaned_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "pdx_customer_idx" ON "gp247_personal_data_export" ("customer_id", "created_at")"#,
    r#"CREATE INDEX IF NOT EXISTS "pdx_status_idx" ON "gp247_personal_data_export" ("status", "expires_at")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
