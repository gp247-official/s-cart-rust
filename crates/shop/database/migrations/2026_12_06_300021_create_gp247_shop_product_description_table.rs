//! Creates `gp247_shop_product_description` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_product_description" (
    "product_id" varchar(36) NOT NULL,
    "lang" varchar(10) NOT NULL,
    "name" varchar(255),
    "keyword" varchar(200),
    "description" varchar(500),
    "content" text
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_description_lang_index" ON "gp247_shop_product_description" ("lang")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_shop_product_description_product_id_lang_unique" ON "gp247_shop_product_description" ("product_id", "lang")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
