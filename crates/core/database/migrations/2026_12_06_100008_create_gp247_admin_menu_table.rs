//! Creates `gp247_admin_menu` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_menu" (
    "id" serial NOT NULL,
    "parent_id" integer NOT NULL DEFAULT 0,
    "sort" integer NOT NULL DEFAULT 0,
    "title" varchar(255) NOT NULL,
    "icon" varchar(50) NOT NULL,
    "uri" varchar(255),
    "type" integer NOT NULL DEFAULT 0,
    "hidden" integer NOT NULL DEFAULT 0,
    "key" varchar(50),
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_admin_menu_key_unique" ON "gp247_admin_menu" ("key")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
