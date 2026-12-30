//! Creates `gp247_languages` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_languages" (
    "id" serial NOT NULL,
    "code" varchar(100) NOT NULL,
    "text" text,
    "position" varchar(100) NOT NULL,
    "location" varchar(10) NOT NULL,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_languages_code_index" ON "gp247_languages" ("code")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_languages_code_location_unique" ON "gp247_languages" ("code", "location")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_languages_location_index" ON "gp247_languages" ("location")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_languages_position_index" ON "gp247_languages" ("position")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
