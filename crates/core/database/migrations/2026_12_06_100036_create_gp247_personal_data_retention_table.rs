//! Creates `gp247_personal_data_retention` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_personal_data_retention" (
    "item_key" varchar(40) NOT NULL,
    "first_allowed_at" timestamp(0) without time zone,
    "enabled_at" timestamp(0) without time zone,
    "last_run_at" timestamp(0) without time zone,
    "next_run_at" timestamp(0) without time zone,
    "last_rows" integer NOT NULL DEFAULT 0,
    "total_rows" bigint NOT NULL DEFAULT 0,
    "last_error" varchar(255),
    "errors" smallint NOT NULL DEFAULT 0,
    "cursor" varchar(100),
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("item_key")
)"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
