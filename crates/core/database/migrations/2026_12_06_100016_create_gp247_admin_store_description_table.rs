//! Creates `gp247_admin_store_description` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_store_description" (
    "store_id" varchar(36) NOT NULL,
    "lang" varchar(10) NOT NULL,
    "name" varchar(255),
    "description" varchar(500),
    "keyword" varchar(200),
    "maintain_content" text,
    "maintain_note" varchar(300),
    PRIMARY KEY ("store_id", "lang")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_admin_store_description_lang_index" ON "gp247_admin_store_description" ("lang")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
