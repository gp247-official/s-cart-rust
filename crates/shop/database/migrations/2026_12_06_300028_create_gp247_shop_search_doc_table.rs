//! Creates `gp247_shop_search_doc` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_search_doc" (
    "id" serial NOT NULL,
    "product_id" varchar(36) NOT NULL,
    "indexed_at" timestamp(0) without time zone,
    "stale" smallint NOT NULL DEFAULT 0,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_shop_search_doc_product_id_unique" ON "gp247_shop_search_doc" ("product_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_search_doc_stale_index" ON "gp247_shop_search_doc" ("stale")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
