//! Creates `gp247_admin_extension`: one row per installed template or declarative plugin, holding the version
//! served, the version awaiting approval, the signing key, the checksum and the approved permission set
//! (ADR-plugin-manager-extension-state-storage). Rust only: S-Cart PHP keeps this state in `gp247_admin_config`.
//!
//! Forward-only: there is no down migration (irreversible once extensions are registered).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-extension-state-storage

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_extension" (
    "id" bigserial NOT NULL,
    "group" varchar(20) NOT NULL,
    "key" varchar(64) NOT NULL,
    "tier" varchar(20) NOT NULL,
    "active_version" varchar(32),
    "pending_version" varchar(32),
    "checksum" varchar(64),
    "pending_checksum" varchar(64),
    "key_id" varchar(16),
    "pending_key_id" varchar(16),
    "permissions" text,
    "permissions_hash" varchar(64),
    "pending_permissions" text,
    "pending_permissions_hash" varchar(64),
    "approved_by" varchar(36),
    "approved_at" timestamp(0) without time zone,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_admin_extension_group_key_unique" ON "gp247_admin_extension" ("group", "key")"#,
];

/// Creates the table and its indexes when they are missing.
///
/// # Errors
///
/// Database failures.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
