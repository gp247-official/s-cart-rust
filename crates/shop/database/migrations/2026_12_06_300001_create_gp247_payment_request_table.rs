//! Creates `gp247_payment_request` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_payment_request" (
    "id" bigserial NOT NULL,
    "direction" varchar(3) NOT NULL,
    "amount" numeric(15,2) NOT NULL,
    "currency" varchar(3) NOT NULL,
    "settled_amount" numeric(15,2) NOT NULL DEFAULT 0.00,
    "status" varchar(20) NOT NULL DEFAULT 'open',
    "purpose" varchar(64) NOT NULL,
    "subject_type" varchar(64),
    "subject_id" varchar(64),
    "party_name" varchar(191),
    "party_email" varchar(191),
    "party_phone" varchar(50),
    "description" text,
    "store_id" varchar(36) NOT NULL,
    "gateway" varchar(32),
    "gateway_ref" varchar(191),
    "public_token_hash" varchar(64),
    "public_token_enc" text,
    "expires_at" timestamp(0) without time zone,
    "created_by" varchar(36),
    "cancelled_by" varchar(36),
    "cancelled_at" timestamp(0) without time zone,
    "metadata" text,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_payment_request_gateway_ref_index" ON "gp247_payment_request" ("gateway_ref")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_payment_request_public_token_hash_unique" ON "gp247_payment_request" ("public_token_hash")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_payment_request_store_id_status_index" ON "gp247_payment_request" ("store_id", "status")"#,
    r#"CREATE INDEX IF NOT EXISTS "payment_request_subject_index" ON "gp247_payment_request" ("purpose", "subject_type", "subject_id")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
