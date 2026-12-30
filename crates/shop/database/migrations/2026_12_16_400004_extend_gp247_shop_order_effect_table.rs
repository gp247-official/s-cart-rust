//! Lets `gp247_shop_order_effect` follow a placed order too (ADR-storefront-customer-mail decision 1): what to remember
//! of the moment it was placed, when its `purchase` event was reported, and at most one row of that kind per order.
//!
//! Only adds nullable columns and an index: no row is changed or removed (none is of the kind `placed` before this
//! version). Undoing it loses only which placed orders were already told about. Forward-only like the schema migrations.
// @aidlc-unit storefront
// @aidlc-story US-SADM-003
// @aidlc-story US-LW-commerce-tracking-events
// @aidlc-adr ADR-storefront-customer-mail

use laravel::db::Transaction;

/// DDL guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"ALTER TABLE "gp247_shop_order_effect" ADD COLUMN IF NOT EXISTS "payload" text"#,
    r#"ALTER TABLE "gp247_shop_order_effect" ADD COLUMN IF NOT EXISTS "purchase_reported_at" timestamp(0) without time zone"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_shop_order_effect_placed_unique" ON "gp247_shop_order_effect" ("order_id") WHERE "kind" = 'placed'"#,
];

/// Adds what is missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
