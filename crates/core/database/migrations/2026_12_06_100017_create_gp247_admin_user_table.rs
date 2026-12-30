//! Creates `gp247_admin_user` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_user" (
    "id" varchar(36) NOT NULL,
    "username" varchar(100) NOT NULL,
    "password" varchar(60) NOT NULL,
    "name" varchar(100) NOT NULL,
    "email" varchar(150) NOT NULL,
    "avatar" varchar(255),
    "status" integer NOT NULL DEFAULT 1,
    "remember_token" varchar(100),
    "password_change_required" smallint NOT NULL DEFAULT 0,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_admin_user_email_unique" ON "gp247_admin_user" ("email")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_admin_user_username_unique" ON "gp247_admin_user" ("username")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
