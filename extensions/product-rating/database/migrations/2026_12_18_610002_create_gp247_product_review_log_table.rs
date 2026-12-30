//! Creates `gp247_product_review_log`: who approved, rejected (with which reason), answered, edited or removed a
//! review, as in the S-Cart PHP ProductRating plugin (US-product-rating-moderation-accountability).
//!
//! Only creates a table: no existing data is touched. Undoing it means `DROP TABLE gp247_product_review_log`, which
//! LOSES the moderation record; forward-only like the schema migrations.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-moderation-accountability
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use laravel::db::Transaction;

/// DDL guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_product_review_log" (
    "id" serial NOT NULL,
    "review_id" integer NOT NULL,
    "action" varchar(32) NOT NULL,
    "reason_code" varchar(32),
    "note" varchar(255),
    "admin_id" varchar(36),
    "customer_id" varchar(36),
    "store_id" varchar(36),
    "created_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "idx_review_log_review" ON "gp247_product_review_log" ("review_id")"#,
];

/// Creates the table when it is missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
