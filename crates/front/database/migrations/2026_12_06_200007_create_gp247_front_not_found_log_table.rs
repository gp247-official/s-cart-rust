//! Creates `gp247_front_not_found_log` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_front_not_found_log" (
    "id" bigserial NOT NULL,
    "store_id" varchar(36) NOT NULL,
    "path" varchar(500) NOT NULL,
    "path_hash" char(40) NOT NULL,
    "hits" integer NOT NULL DEFAULT 1,
    "referer" varchar(500),
    "first_seen_at" timestamp(0) without time zone,
    "last_seen_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_front_not_found_log_store_id_last_seen_at_index" ON "gp247_front_not_found_log" ("store_id", "last_seen_at")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_front_not_found_log_store_id_path_hash_unique" ON "gp247_front_not_found_log" ("store_id", "path_hash")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
