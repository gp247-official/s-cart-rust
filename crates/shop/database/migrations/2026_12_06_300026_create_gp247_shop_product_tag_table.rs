//! Creates `gp247_shop_product_tag` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_product_tag" (
    "id" serial NOT NULL,
    "name" varchar(100) NOT NULL,
    "alias" varchar(120) NOT NULL,
    "status" smallint NOT NULL DEFAULT 1,
    "sort" integer NOT NULL DEFAULT 0,
    "store_id" varchar(36) NOT NULL DEFAULT '1',
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_shop_product_tag_alias_unique" ON "gp247_shop_product_tag" ("alias")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_tag_status_index" ON "gp247_shop_product_tag" ("status")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_tag_store_id_index" ON "gp247_shop_product_tag" ("store_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
