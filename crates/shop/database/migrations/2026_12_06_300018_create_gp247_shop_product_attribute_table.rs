//! Creates `gp247_shop_product_attribute` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_product_attribute" (
    "id" bigserial NOT NULL,
    "name" varchar(255) NOT NULL,
    "attribute_group_id" integer NOT NULL,
    "product_id" varchar(36) NOT NULL,
    "add_price" numeric(15,2) NOT NULL DEFAULT 0.00,
    "slug" varchar(255) NOT NULL DEFAULT '',
    "sort" integer NOT NULL DEFAULT 0,
    "status" smallint NOT NULL DEFAULT 1,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_attribute_product_id_attribute_group_id_inde" ON "gp247_shop_product_attribute" ("product_id", "attribute_group_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
