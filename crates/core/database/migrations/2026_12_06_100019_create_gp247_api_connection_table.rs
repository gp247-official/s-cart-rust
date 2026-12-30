//! Creates `gp247_api_connection` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_api_connection" (
    "id" serial NOT NULL,
    "description" varchar(500) NOT NULL,
    "apiconnection" varchar(50) NOT NULL,
    "apikey_hash" char(64),
    "expire" date,
    "last_active" timestamp(0) without time zone,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    "status" smallint NOT NULL DEFAULT 0,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_api_connection_apiconnection_unique" ON "gp247_api_connection" ("apiconnection")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_api_connection_apikey_hash_index" ON "gp247_api_connection" ("apikey_hash")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
