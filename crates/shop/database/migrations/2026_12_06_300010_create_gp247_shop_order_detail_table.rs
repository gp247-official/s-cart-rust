//! Creates `gp247_shop_order_detail` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_order_detail" (
    "id" varchar(36) NOT NULL,
    "order_id" varchar(36) NOT NULL,
    "product_id" varchar(36) NOT NULL,
    "name" varchar(255) NOT NULL,
    "price" numeric(15,2) NOT NULL DEFAULT 0.00,
    "qty" numeric(15,2) NOT NULL DEFAULT 0.00,
    "store_id" varchar(36) NOT NULL DEFAULT '1',
    "total_price" numeric(15,2) NOT NULL DEFAULT 0.00,
    "discount" numeric(15,2) NOT NULL DEFAULT 0.00,
    "tax" numeric(15,2) NOT NULL DEFAULT 0.00,
    "tax_rate" numeric(8,4) NOT NULL DEFAULT 0.0000,
    "sku" varchar(50) NOT NULL,
    "currency" varchar(10) NOT NULL,
    "exchange_rate" numeric(16,6),
    "attribute" text,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
