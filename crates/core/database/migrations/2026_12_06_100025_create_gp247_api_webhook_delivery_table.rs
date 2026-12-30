//! Creates `gp247_api_webhook_delivery` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_api_webhook_delivery" (
    "id" bigserial NOT NULL,
    "webhook_id" bigint NOT NULL,
    "event_id" bigint NOT NULL,
    "attempts" smallint NOT NULL DEFAULT 0,
    "status" varchar(10) NOT NULL,
    "next_attempt_at" timestamp(0) without time zone,
    "last_status_code" smallint,
    "last_error" varchar(255),
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_api_webhook_delivery_status_next_attempt_at_index" ON "gp247_api_webhook_delivery" ("status", "next_attempt_at")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_api_webhook_delivery_updated_at_index" ON "gp247_api_webhook_delivery" ("updated_at")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_api_webhook_delivery_webhook_id_id_index" ON "gp247_api_webhook_delivery" ("webhook_id", "id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
