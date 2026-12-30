//! Creates `gp247_payment_movement` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_payment_movement" (
    "id" bigserial NOT NULL,
    "request_id" bigint NOT NULL,
    "type" varchar(10) NOT NULL,
    "amount" numeric(15,2) NOT NULL,
    "currency" varchar(3) NOT NULL,
    "gateway" varchar(32) NOT NULL,
    "gateway_ref" varchar(191),
    "method" varchar(10) NOT NULL,
    "reference" varchar(191),
    "paid_at" timestamp(0) without time zone,
    "admin_id" varchar(36),
    "note" text,
    "reversed_at" timestamp(0) without time zone,
    "metadata" text,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_payment_movement_gateway_ref_unique" ON "gp247_payment_movement" ("gateway_ref")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_payment_movement_request_id_index" ON "gp247_payment_movement" ("request_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
