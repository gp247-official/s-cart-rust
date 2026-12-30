//! Creates `gp247_shop_shipment` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_shipment" (
    "id" varchar(36) NOT NULL,
    "order_id" varchar(36) NOT NULL,
    "store_id" varchar(36) NOT NULL,
    "plugin_key" varchar(100) NOT NULL,
    "service_code" varchar(100),
    "tracking_number" varchar(100),
    "tracking_url" varchar(500),
    "provider_reference" varchar(191),
    "status" varchar(30) NOT NULL DEFAULT 'pending',
    "provider_status" varchar(50),
    "fee" numeric(15,2) NOT NULL DEFAULT 0.00,
    "cod_amount" numeric(15,2) NOT NULL DEFAULT 0.00,
    "currency" varchar(10),
    "weight_grams" integer NOT NULL DEFAULT 0,
    "request" text,
    "meta" text,
    "last_synced_at" timestamp(0) without time zone,
    "cancelled_at" timestamp(0) without time zone,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_shipment_order_id_index" ON "gp247_shop_shipment" ("order_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_shipment_status_index" ON "gp247_shop_shipment" ("status")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_shipment_store_id_index" ON "gp247_shop_shipment" ("store_id")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "shop_shipment_carrier_tracking_unique" ON "gp247_shop_shipment" ("plugin_key", "tracking_number")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
