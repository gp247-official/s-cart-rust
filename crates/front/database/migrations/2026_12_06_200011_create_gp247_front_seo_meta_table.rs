//! Creates `gp247_front_seo_meta` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_front_seo_meta" (
    "id" bigserial NOT NULL,
    "type" varchar(50) NOT NULL,
    "content_id" varchar(64) NOT NULL,
    "noindex" smallint NOT NULL DEFAULT 0,
    "nofollow" smallint NOT NULL DEFAULT 0,
    "og_image" varchar(255),
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_front_seo_meta_type_content_id_unique" ON "gp247_front_seo_meta" ("type", "content_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_front_seo_meta_type_noindex_index" ON "gp247_front_seo_meta" ("type", "noindex")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
