//! Creates `gp247_shop_supplier` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_supplier" (
    "id" varchar(36) NOT NULL,
    "name" varchar(255) NOT NULL,
    "alias" varchar(120) NOT NULL,
    "email" varchar(150),
    "phone" varchar(20),
    "image" varchar(255),
    "address" varchar(100),
    "url" varchar(100),
    "status" smallint NOT NULL DEFAULT 1,
    "store_id" varchar(36) NOT NULL DEFAULT '1',
    "sort" integer NOT NULL DEFAULT 0,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_supplier_alias_index" ON "gp247_shop_supplier" ("alias")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_supplier_store_id_index" ON "gp247_shop_supplier" ("store_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_supplier_updated_at_index" ON "gp247_shop_supplier" ("updated_at")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
