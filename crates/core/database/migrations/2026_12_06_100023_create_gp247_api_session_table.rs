//! Creates `gp247_api_session` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_api_session" (
    "id" varchar(36) NOT NULL,
    "tokenable_type" varchar(255) NOT NULL,
    "tokenable_id" varchar(36) NOT NULL,
    "audience" varchar(16) NOT NULL,
    "name" varchar(100),
    "ip" varchar(45),
    "user_agent" varchar(255),
    "abilities" text,
    "access_token_id" bigint,
    "refreshable" smallint NOT NULL DEFAULT 0,
    "refresh_expires_at" timestamp(0) without time zone,
    "last_used_at" timestamp(0) without time zone,
    "revoked_at" timestamp(0) without time zone,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_api_session_access_token_id_index" ON "gp247_api_session" ("access_token_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_api_session_tokenable_type_tokenable_id_index" ON "gp247_api_session" ("tokenable_type", "tokenable_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
