//! Creates `gp247_front_seo_meta_description` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_front_seo_meta_description" (
    "seo_meta_id" bigint NOT NULL,
    "lang" varchar(10) NOT NULL,
    "title" varchar(255),
    "description" varchar(500),
    "canonical" varchar(500)
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_front_seo_meta_description_seo_meta_id_lang_unique" ON "gp247_front_seo_meta_description" ("seo_meta_id", "lang")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
