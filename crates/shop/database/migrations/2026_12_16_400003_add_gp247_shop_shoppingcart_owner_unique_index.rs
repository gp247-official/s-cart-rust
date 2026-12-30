//! Adds a unique index on the owner of a saved cart — customer, list and store — so saving a cart replaces its one row
//! instead of adding another (ADR-storefront-customer-cart-mirror decision 1).
//!
//! Only adds an index: no row is changed or removed. No earlier version of this build writes the table; when it holds
//! two rows of one owner all the same, creating the index fails with their values and nothing is changed. Down:
//! `DROP INDEX gp247_shop_shoppingcart_owner_unique` (saving a cart then fails). Forward-only like the schema
//! migrations.
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-adr ADR-storefront-customer-cart-mirror

use laravel::db::Transaction;

/// DDL guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_shop_shoppingcart_owner_unique" ON "gp247_shop_shoppingcart" ("identifier", "instance", "store_id")"#,
];

/// Creates the index when it is missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
