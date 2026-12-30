//! Creates `gp247_personal_data_erasure` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_personal_data_erasure" (
    "id" varchar(26) NOT NULL,
    "customer_id" varchar(64),
    "origin" varchar(20) NOT NULL,
    "job_id" varchar(26),
    "requested_at" timestamp(0) without time zone,
    "completed_at" timestamp(0) without time zone,
    "outcome" text,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "pde_customer_idx" ON "gp247_personal_data_erasure" ("customer_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "pde_requested_idx" ON "gp247_personal_data_erasure" ("requested_at")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
