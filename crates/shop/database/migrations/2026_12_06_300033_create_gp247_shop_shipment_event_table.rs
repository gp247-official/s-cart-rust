//! Creates `gp247_shop_shipment_event` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_shipment_event" (
    "id" bigserial NOT NULL,
    "shipment_id" varchar(36) NOT NULL,
    "status" varchar(30),
    "provider_status" varchar(50),
    "occurred_at" timestamp(0) without time zone,
    "message" varchar(500),
    "source" varchar(20) NOT NULL DEFAULT 'sync',
    "dedupe_key" varchar(191) NOT NULL,
    "created_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_shop_shipment_event_dedupe_key_unique" ON "gp247_shop_shipment_event" ("dedupe_key")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_shipment_event_shipment_id_index" ON "gp247_shop_shipment_event" ("shipment_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
