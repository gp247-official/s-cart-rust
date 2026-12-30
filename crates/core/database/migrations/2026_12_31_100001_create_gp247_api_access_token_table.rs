//! Creates `gp247_api_access_token`: the access token an API session currently answers to. S-Cart PHP keeps it in the table of
//! Laravel Sanctum, which has no counterpart here. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-token-lifetime
// @aidlc-adr ADR-compat-foundation-api-token-model

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_api_access_token" (
    "id" bigserial NOT NULL,
    "session_id" varchar(36) NOT NULL,
    "token_hash" char(64) NOT NULL,
    "owner_mark" char(64) NOT NULL,
    "expires_at" timestamp(0) without time zone NOT NULL,
    "created_at" timestamp(0) without time zone NOT NULL,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_api_access_token_session_id_index" ON "gp247_api_access_token" ("session_id")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_api_access_token_token_hash_unique" ON "gp247_api_access_token" ("token_hash")"#,
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
