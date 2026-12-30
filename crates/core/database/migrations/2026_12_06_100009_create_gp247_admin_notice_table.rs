//! Creates `gp247_admin_notice` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_notice" (
    "id" bigserial NOT NULL,
    "type" varchar(255) NOT NULL,
    "type_id" varchar(36),
    "status" integer NOT NULL DEFAULT 0,
    "admin_id" varchar(36),
    "admin_created" varchar(36) NOT NULL,
    "content" text NOT NULL,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_notice_admin_id_index" ON "gp247_admin_notice" ("admin_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_notice_status_index" ON "gp247_admin_notice" ("status")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_notice_type_id_index" ON "gp247_admin_notice" ("type_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_notice_type_index" ON "gp247_admin_notice" ("type")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
