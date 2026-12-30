//! Creates `gp247_personal_data_request_log` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_personal_data_request_log" (
    "id" varchar(26) NOT NULL,
    "request_id" varchar(26),
    "event" varchar(40) NOT NULL,
    "actor_type" varchar(20) NOT NULL,
    "actor_id" varchar(64),
    "ip" varchar(45),
    "reason" varchar(500),
    "context" text,
    "created_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "pdrl_created_idx" ON "gp247_personal_data_request_log" ("created_at")"#,
    r#"CREATE INDEX IF NOT EXISTS "pdrl_request_idx" ON "gp247_personal_data_request_log" ("request_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
