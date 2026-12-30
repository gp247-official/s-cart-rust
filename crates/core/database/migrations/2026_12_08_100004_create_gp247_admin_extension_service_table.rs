//! Creates `gp247_admin_extension_service`: what only an external service plugin (P2) needs next to its
//! `gp247_admin_extension` record (same `key`, group `Plugins`) — the base URL, the approved and the pending
//! manifest the service served, whether it may live on a private network, and the state of its
//! circuit breaker and health checks (ADR-plugin-manager-service-registration-and-health §1). The shared key is a
//! secret row of `gp247_admin_config`, so `gp247:secret-rotate` re-encrypts it with the other configuration secrets.
//!
//! Forward-only: there is no down migration (irreversible once services are registered).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-service-registration-and-health
// @aidlc-adr ADR-plugin-manager-extension-state-storage

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_admin_extension_service" (
    "id" bigserial NOT NULL,
    "key" varchar(64) NOT NULL,
    "base_url" varchar(255) NOT NULL,
    "manifest" text,
    "pending_manifest" text,
    "allow_private_network" boolean NOT NULL DEFAULT false,
    "circuit" varchar(10) NOT NULL DEFAULT 'closed',
    "opened_at" timestamp(0) without time zone,
    "last_ok_at" timestamp(0) without time zone,
    "last_checked_at" timestamp(0) without time zone,
    "last_error" varchar(64),
    "reported_version" varchar(32),
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_admin_extension_service_key_unique" ON "gp247_admin_extension_service" ("key")"#,
];

/// Creates the table and its index when they are missing.
///
/// # Errors
///
/// Database failures.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::schema::apply_statements(tx, STATEMENTS).await
}
