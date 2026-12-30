//! Creates `gp247_personal_data_request` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_personal_data_request" (
    "id" varchar(26) NOT NULL,
    "kind" varchar(20) NOT NULL,
    "source" varchar(20) NOT NULL,
    "channel" varchar(20),
    "status" varchar(30) NOT NULL,
    "customer_id" varchar(64),
    "email_hash" char(64),
    "email_enc" text,
    "store_id" varchar(64) NOT NULL DEFAULT '1',
    "received_at" timestamp(0) without time zone,
    "due_at" timestamp(0) without time zone,
    "wait_until" timestamp(0) without time zone,
    "next_check_at" timestamp(0) without time zone,
    "executed_at" timestamp(0) without time zone,
    "closed_at" timestamp(0) without time zone,
    "checked_at" timestamp(0) without time zone,
    "erasure_id" varchar(26),
    "job_id" varchar(26),
    "created_by" varchar(64),
    "note" text,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "pdr_customer_idx" ON "gp247_personal_data_request" ("customer_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "pdr_erasure_idx" ON "gp247_personal_data_request" ("erasure_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "pdr_status_due_idx" ON "gp247_personal_data_request" ("status", "due_at")"#,
    r#"CREATE INDEX IF NOT EXISTS "pdr_store_idx" ON "gp247_personal_data_request" ("store_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
