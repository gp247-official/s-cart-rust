//! Creates `gp247_api_idempotency` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_api_idempotency" (
    "id" bigserial NOT NULL,
    "scope" varchar(100) NOT NULL,
    "key_hash" char(64) NOT NULL,
    "request_hash" char(64) NOT NULL,
    "status" varchar(10) NOT NULL,
    "response_status" smallint,
    "response_body" text,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_api_idempotency_created_at_index" ON "gp247_api_idempotency" ("created_at")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_api_idempotency_scope_key_hash_unique" ON "gp247_api_idempotency" ("scope", "key_hash")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
