//! Makes the codes of banner types and link groups unique within a store instead of across the whole table, so every
//! store can own the codes templates look up (`menu`, `footer`, `banner`). Same change as S-Cart PHP front 3.16.1.
//!
//! No row is changed or removed: codes unique in the table are unique in each store. The new index is created before
//! the old one is dropped, so a table is never without a unique index. Forward-only (irreversible): the old index
//! cannot come back once two stores use one code.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-store-1to1-schema
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-003
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL guarded with `IF NOT EXISTS` / `IF EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_front_banner_type_store_id_code_unique" ON "gp247_front_banner_type" ("store_id", "code")"#,
    r#"DROP INDEX IF EXISTS "gp247_front_banner_type_code_unique""#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "gp247_front_link_group_store_id_code_unique" ON "gp247_front_link_group" ("store_id", "code")"#,
    r#"DROP INDEX IF EXISTS "gp247_front_link_group_code_unique""#,
];

/// Replaces the two indexes.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
