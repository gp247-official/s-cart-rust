//! Creates `gp247_personal_data_job` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_personal_data_job" (
    "id" varchar(26) NOT NULL,
    "kind" varchar(20) NOT NULL,
    "status" varchar(20) NOT NULL,
    "subject_customer_id" varchar(64),
    "origin" varchar(20) NOT NULL,
    "actor_guard" varchar(20),
    "actor_id" varchar(64),
    "erasure_id" varchar(26),
    "cursor" text,
    "lease_owner" varchar(40),
    "lease_until" timestamp(0) without time zone,
    "attempts" integer NOT NULL DEFAULT 0,
    "error" varchar(500),
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "pdj_status_idx" ON "gp247_personal_data_job" ("status", "lease_until")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
