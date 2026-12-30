//! Creates `gp247_shop_search_posting` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_search_posting" (
    "term_id" integer NOT NULL,
    "lang" varchar(10) NOT NULL,
    "doc_id" integer NOT NULL,
    "weight" smallint NOT NULL DEFAULT 0,
    PRIMARY KEY ("term_id", "lang", "doc_id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_search_posting_doc_id_index" ON "gp247_shop_search_posting" ("doc_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
