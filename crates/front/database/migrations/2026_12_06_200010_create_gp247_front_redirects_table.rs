//! Creates `gp247_front_redirects` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_front_redirects" (
    "id" serial NOT NULL,
    "from" varchar(500) NOT NULL,
    "to" varchar(500) NOT NULL,
    "code" smallint NOT NULL DEFAULT 301,
    "store_id" varchar(36) NOT NULL,
    "status" smallint NOT NULL DEFAULT 1,
    "source" varchar(10) NOT NULL DEFAULT 'manual',
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_front_redirects_from_index" ON "gp247_front_redirects" ("from")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_front_redirects_store_id_index" ON "gp247_front_redirects" ("store_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
