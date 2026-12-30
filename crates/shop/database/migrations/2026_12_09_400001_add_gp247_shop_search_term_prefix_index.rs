//! Adds a pattern index on `gp247_shop_search_term.term` so the prefix lookups of the product search
//! (`term LIKE 'x%'`) use a B-tree under any database collation (ADR-storefront-product-search-index decision 8).
//!
//! Only adds an index: no data is changed or lost. Down: `DROP INDEX gp247_shop_search_term_term_pattern_index`
//! (safe; searches only get slower). Forward-only like the schema migrations.
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-adr ADR-storefront-product-search-index

use laravel::db::Transaction;

/// DDL guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_search_term_term_pattern_index" ON "gp247_shop_search_term" ("term" varchar_pattern_ops)"#,
];

/// Creates the index when it is missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
