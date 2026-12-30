//! Creates `gp247_product_review_image` as in the S-Cart PHP ProductRating plugin. The Rust edition does not take
//! photos yet (US-product-rating-photo-toggle after 1.0); the table exists so the schema stays shared with PHP.
//!
//! Only creates a table: no existing data is touched. Undoing it means `DROP TABLE gp247_product_review_image`;
//! forward-only like the schema migrations.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-photo-toggle
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use laravel::db::Transaction;

/// DDL guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_product_review_image" (
    "id" serial NOT NULL,
    "review_id" integer NOT NULL,
    "image" varchar(255) NOT NULL,
    "sort" integer NOT NULL DEFAULT 0,
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "idx_review_image_review" ON "gp247_product_review_image" ("review_id")"#,
];

/// Creates the table when it is missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
