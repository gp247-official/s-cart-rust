//! Creates `gp247_shop_order_effect`: the side effects a status change started after commit, with their outcome, so
//! the order screen can warn about failed plugin hooks and run them again (ADR-shop-admin-order-status-durable-workflow
//! decision 4). Rust only: the framework lists workflow runs only from the command line.
//!
//! Only creates a table: no existing data is touched. Undoing it means `DROP TABLE gp247_shop_order_effect`, which loses
//! only the record of past side effects (the orders and their history stay). Forward-only like the schema migrations.
// @aidlc-unit shop-admin
// @aidlc-story US-shop-admin-order-side-effects-durable
// @aidlc-adr ADR-shop-admin-order-status-durable-workflow

use laravel::db::Transaction;

/// DDL guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_order_effect" (
    "id" bigserial NOT NULL,
    "order_id" varchar(36) NOT NULL,
    "store_id" varchar(36) NOT NULL DEFAULT '1',
    "history_id" varchar(36),
    "kind" varchar(32) NOT NULL,
    "old_status" integer NOT NULL DEFAULT 0,
    "new_status" integer NOT NULL DEFAULT 0,
    "status" varchar(16) NOT NULL,
    "hooks" text NOT NULL DEFAULT '[]',
    "failed_hooks" text NOT NULL DEFAULT '[]',
    "error" varchar(500),
    "attempt" integer NOT NULL DEFAULT 1,
    "run_id" varchar(36),
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_order_effect_order_id_created_at_index" ON "gp247_shop_order_effect" ("order_id", "created_at")"#,
];

/// Creates the table when it is missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
