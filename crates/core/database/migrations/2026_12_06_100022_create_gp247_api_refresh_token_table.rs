//! Creates `gp247_api_refresh_token` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_api_refresh_token" (
    "id" bigserial NOT NULL,
    "session_id" varchar(36) NOT NULL,
    "token_hash" char(64) NOT NULL,
    "expires_at" timestamp(0) without time zone,
    "used_at" timestamp(0) without time zone,
    "created_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_api_refresh_token_session_id_index" ON "gp247_api_refresh_token" ("session_id")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_api_refresh_token_token_hash_unique" ON "gp247_api_refresh_token" ("token_hash")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
