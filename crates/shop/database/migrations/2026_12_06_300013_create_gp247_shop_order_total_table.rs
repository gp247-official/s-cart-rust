//! Creates `gp247_shop_order_total` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_order_total" (
    "id" varchar(36) NOT NULL,
    "order_id" varchar(36) NOT NULL,
    "title" varchar(255) NOT NULL,
    "code" varchar(100) NOT NULL,
    "value" numeric(15,2) NOT NULL DEFAULT 0.00,
    "text" varchar(200),
    "sort" integer NOT NULL DEFAULT 1,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_order_total_order_id_index" ON "gp247_shop_order_total" ("order_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
