//! Creates `gp247_front_subscribe` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_front_subscribe" (
    "id" varchar(36) NOT NULL,
    "email" varchar(150) NOT NULL,
    "phone" varchar(20),
    "content" varchar(300),
    "status" smallint NOT NULL DEFAULT 1,
    "store_id" varchar(36) NOT NULL DEFAULT '1',
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_front_subscribe_email_index" ON "gp247_front_subscribe" ("email")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_front_subscribe_store_id_index" ON "gp247_front_subscribe" ("store_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
