//! Adds indexes on the order of its lines and history: both tables have only their primary key, so every order a
//! customer opens and every order placed read them whole (ADR-storefront-place-order-web).
//!
//! Only adds indexes: no row is changed or removed. Down: drop them. Forward-only like the schema migrations.
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-adr ADR-storefront-place-order-web

use laravel::db::Transaction;

/// DDL guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_order_detail_order_id_index" ON "gp247_shop_order_detail" ("order_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_order_history_order_id_index" ON "gp247_shop_order_history" ("order_id")"#,
];

/// Creates the indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
