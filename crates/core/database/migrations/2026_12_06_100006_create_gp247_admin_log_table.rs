//! Creates `gp247_admin_log` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_log" (
    "id" bigserial NOT NULL,
    "user_id" varchar(36) NOT NULL,
    "path" varchar(255) NOT NULL,
    "method" varchar(10) NOT NULL,
    "ip" varchar(255) NOT NULL,
    "user_agent" varchar(255),
    "input" text NOT NULL,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_log_created_at_index" ON "gp247_admin_log" ("created_at")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_log_user_id_index" ON "gp247_admin_log" ("user_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
