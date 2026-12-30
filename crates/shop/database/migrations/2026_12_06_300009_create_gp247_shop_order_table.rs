//! Creates `gp247_shop_order` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_order" (
    "id" varchar(36) NOT NULL,
    "customer_id" varchar(36) NOT NULL,
    "domain" varchar(255),
    "subtotal" numeric(15,2) DEFAULT 0.00,
    "shipping" numeric(15,2) DEFAULT 0.00,
    "discount" numeric(15,2) DEFAULT 0.00,
    "payment_status" integer NOT NULL DEFAULT 1,
    "shipping_status" integer NOT NULL DEFAULT 1,
    "status" integer NOT NULL DEFAULT 0,
    "stock_returned_at" timestamp(0) without time zone,
    "tax" numeric(15,2) DEFAULT 0.00,
    "other_fee" numeric(15,2) DEFAULT 0.00,
    "total" numeric(15,2) DEFAULT 0.00,
    "currency" varchar(10) NOT NULL,
    "exchange_rate" numeric(16,6),
    "received" numeric(15,2) DEFAULT 0.00,
    "balance" numeric(15,2) DEFAULT 0.00,
    "first_name" varchar(100) NOT NULL,
    "last_name" varchar(100),
    "first_name_kana" varchar(100),
    "last_name_kana" varchar(100),
    "city" varchar(100),
    "district" varchar(100),
    "address1" varchar(100),
    "address2" varchar(100),
    "address3" varchar(100),
    "address_meta" text,
    "country" varchar(10) DEFAULT 'VN',
    "company" varchar(100),
    "postcode" varchar(10),
    "phone" varchar(20),
    "email" varchar(150),
    "comment" varchar(300),
    "payment_method" varchar(100),
    "shipping_method" varchar(100),
    "user_agent" varchar(255),
    "device_type" varchar(20) DEFAULT 'other',
    "ip" varchar(100),
    "transaction" varchar(100),
    "checkout_token" varchar(64),
    "store_id" varchar(36) DEFAULT '1',
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    "shipping_service" varchar(100),
    "shipping_rate" text,
    "ward" varchar(100),
    "channel" varchar(10),
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_shop_order_checkout_token_unique" ON "gp247_shop_order" ("checkout_token")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_order_customer_id_index" ON "gp247_shop_order" ("customer_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_order_device_type_index" ON "gp247_shop_order" ("device_type")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_order_store_id_index" ON "gp247_shop_order" ("store_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_order_updated_at_index" ON "gp247_shop_order" ("updated_at")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
