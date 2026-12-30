//! Creates `gp247_shop_customer` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_customer" (
    "id" varchar(36) NOT NULL,
    "first_name" varchar(100) NOT NULL,
    "last_name" varchar(100),
    "first_name_kana" varchar(100),
    "last_name_kana" varchar(100),
    "email" varchar(150),
    "sex" smallint,
    "birthday" date,
    "password" varchar(100),
    "address_id" varchar(36) NOT NULL DEFAULT '0',
    "postcode" varchar(10),
    "city" varchar(100),
    "district" varchar(100),
    "address1" varchar(100),
    "address2" varchar(100),
    "address3" varchar(100),
    "address_meta" text,
    "company" varchar(100),
    "country" varchar(10) DEFAULT 'VN',
    "phone" varchar(20),
    "store_id" varchar(36) NOT NULL DEFAULT '1',
    "remember_token" varchar(100),
    "status" smallint NOT NULL DEFAULT 1,
    "group" smallint NOT NULL DEFAULT 1,
    "email_verified_at" timestamp(0) without time zone,
    "last_login_at" timestamp(0) without time zone,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    "ward" varchar(100),
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_customer_address_id_index" ON "gp247_shop_customer" ("address_id")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_shop_customer_email_unique" ON "gp247_shop_customer" ("email")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_customer_store_id_index" ON "gp247_shop_customer" ("store_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_customer_updated_at_index" ON "gp247_shop_customer" ("updated_at")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
