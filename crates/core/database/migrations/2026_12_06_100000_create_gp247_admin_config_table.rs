//! Creates `gp247_admin_config` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_config" (
    "id" serial NOT NULL,
    "group" varchar(50),
    "code" varchar(50) NOT NULL,
    "key" varchar(50) NOT NULL,
    "value" text,
    "security" integer DEFAULT 0,
    "store_id" varchar(36) NOT NULL DEFAULT '0',
    "sort" integer NOT NULL DEFAULT 0,
    "detail" varchar(200),
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_config_code_index" ON "gp247_admin_config" ("code")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_admin_config_key_store_id_unique" ON "gp247_admin_config" ("key", "store_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
