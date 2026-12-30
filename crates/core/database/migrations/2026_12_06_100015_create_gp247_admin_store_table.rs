//! Creates `gp247_admin_store` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_store" (
    "id" varchar(36) NOT NULL,
    "logo" varchar(255),
    "icon" varchar(255),
    "og_image" varchar(255),
    "phone" varchar(20),
    "long_phone" varchar(100),
    "email" varchar(150),
    "time_active" varchar(200),
    "address" varchar(300),
    "office" varchar(300),
    "warehouse" varchar(300),
    "template" varchar(100),
    "domain" varchar(100),
    "partner" integer NOT NULL DEFAULT 0,
    "code" varchar(20),
    "language" varchar(10) NOT NULL,
    "currency" varchar(10) NOT NULL,
    "status" integer NOT NULL DEFAULT 1,
    "active" integer NOT NULL DEFAULT 1,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_admin_store_code_unique" ON "gp247_admin_store" ("code")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_store_domain_index" ON "gp247_admin_store" ("domain")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_store_partner_index" ON "gp247_admin_store" ("partner")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
