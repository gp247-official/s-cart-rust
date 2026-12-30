//! Creates `gp247_front_layout_block` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_front_layout_block" (
    "id" varchar(36) NOT NULL,
    "name" varchar(255) NOT NULL,
    "position" varchar(100) NOT NULL,
    "page" varchar(200),
    "type" varchar(200) NOT NULL,
    "text" text,
    "status" smallint NOT NULL DEFAULT 0,
    "sort" integer NOT NULL DEFAULT 0,
    "store_id" varchar(36) NOT NULL DEFAULT '1',
    "template" varchar(50) NOT NULL,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_front_layout_block_store_id_index" ON "gp247_front_layout_block" ("store_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_front_layout_block_template_index" ON "gp247_front_layout_block" ("template")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
