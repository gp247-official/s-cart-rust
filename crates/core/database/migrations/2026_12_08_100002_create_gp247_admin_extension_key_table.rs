//! Creates `gp247_admin_extension_key`: Ed25519 public keys an administrator trusts for signed packages. Keys are
//! revoked, never deleted, so the log keeps naming them (ADR-plugin-manager-extension-state-storage).
//!
//! Forward-only: there is no down migration (irreversible once keys are registered).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-extension-state-storage
// @aidlc-adr ADR-plugin-manager-package-signature-checksum

use laravel::db::Transaction;

/// DDL for the table; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[r#"CREATE TABLE IF NOT EXISTS "gp247_admin_extension_key" (
    "id" varchar(16) NOT NULL,
    "public_key" varchar(64) NOT NULL,
    "label" varchar(100) NOT NULL,
    "added_by" varchar(36),
    "created_at" timestamp(0) without time zone,
    "revoked_at" timestamp(0) without time zone,
    "revoked_by" varchar(36),
    PRIMARY KEY ("id")
)"#];

/// Creates the table when it is missing.
///
/// # Errors
///
/// Database failures.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
