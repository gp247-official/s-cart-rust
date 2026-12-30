//! Creates `gp247_shop_customer_address` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_customer_address" (
    "id" varchar(36) NOT NULL,
    "customer_id" varchar(36) NOT NULL,
    "first_name" varchar(100) NOT NULL,
    "last_name" varchar(100),
    "first_name_kana" varchar(100),
    "last_name_kana" varchar(100),
    "postcode" varchar(10),
    "city" varchar(100),
    "district" varchar(100),
    "address1" varchar(100),
    "address2" varchar(100),
    "address3" varchar(100),
    "address_meta" text,
    "country" varchar(10) DEFAULT 'VN',
    "phone" varchar(20),
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    "ward" varchar(100),
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_customer_address_customer_id_index" ON "gp247_shop_customer_address" ("customer_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
