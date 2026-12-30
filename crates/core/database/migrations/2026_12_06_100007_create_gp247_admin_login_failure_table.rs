//! Creates `gp247_admin_login_failure` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_login_failure" (
    "id" bigserial NOT NULL,
    "audience" varchar(30) NOT NULL,
    "channel" varchar(10) NOT NULL,
    "identity" varchar(191),
    "account_id" varchar(64),
    "reason" varchar(20) NOT NULL,
    "ip" varchar(45),
    "user_agent" varchar(255),
    "created_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_login_failure_audience_created_at_index" ON "gp247_admin_login_failure" ("audience", "created_at")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_login_failure_created_at_index" ON "gp247_admin_login_failure" ("created_at")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_login_failure_ip_created_at_index" ON "gp247_admin_login_failure" ("ip", "created_at")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
