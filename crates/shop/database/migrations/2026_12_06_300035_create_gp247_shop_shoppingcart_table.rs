//! Creates `gp247_shop_shoppingcart` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_shoppingcart" (
    "identifier" varchar(100) NOT NULL,
    "instance" varchar(100) NOT NULL,
    "content" text NOT NULL,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    "store_id" varchar(36) NOT NULL DEFAULT '1'
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_shoppingcart_identifier_instance_index" ON "gp247_shop_shoppingcart" ("identifier", "instance")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_shoppingcart_store_id_index" ON "gp247_shop_shoppingcart" ("store_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_shoppingcart_updated_at_index" ON "gp247_shop_shoppingcart" ("updated_at")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
