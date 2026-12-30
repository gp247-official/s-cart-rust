//! Creates `gp247_shop_order_transaction` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_order_transaction" (
    "id" varchar(36) NOT NULL,
    "order_id" varchar(36) NOT NULL,
    "type" varchar(255) NOT NULL CHECK ("type" IN ('payment','refund')),
    "amount" numeric(15,2) NOT NULL,
    "amount_base" numeric(15,2) NOT NULL DEFAULT 0.00,
    "currency" varchar(10),
    "exchange_rate" numeric(16,6),
    "method" varchar(100),
    "gateway_transaction_id" varchar(100),
    "paid_at" timestamp(0) without time zone,
    "admin_id" varchar(36),
    "customer_id" varchar(36),
    "note" text,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    "deleted_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_shop_order_transaction_gateway_transaction_id_unique" ON "gp247_shop_order_transaction" ("gateway_transaction_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_order_transaction_order_id_index" ON "gp247_shop_order_transaction" ("order_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_order_transaction_paid_at_index" ON "gp247_shop_order_transaction" ("paid_at")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
