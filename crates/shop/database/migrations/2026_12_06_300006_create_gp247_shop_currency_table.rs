//! Creates `gp247_shop_currency` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_currency" (
    "id" serial NOT NULL,
    "name" varchar(255) NOT NULL,
    "code" varchar(10) NOT NULL,
    "symbol" varchar(10) NOT NULL,
    "exchange_rate" numeric(16,6) NOT NULL,
    "precision" smallint NOT NULL DEFAULT 2,
    "symbol_first" smallint NOT NULL DEFAULT 0,
    "thousands" varchar(255) NOT NULL DEFAULT ',',
    "status" smallint NOT NULL DEFAULT 0,
    "is_base" smallint NOT NULL DEFAULT 0,
    "sort" integer NOT NULL DEFAULT 0,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_shop_currency_code_unique" ON "gp247_shop_currency" ("code")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
