//! Creates `gp247_product_review` with the columns of the S-Cart PHP ProductRating plugin (1.2.1), so the review
//! rules, the marketplace columns and later features share one schema with PHP (ADR-plugin-manager-bundled-product-rating).
//!
//! Only creates a table: no existing data is touched. Undoing it means `DROP TABLE gp247_product_review`, which LOSES
//! every review; forward-only like the schema migrations.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-submit-review
// @aidlc-story US-product-rating-per-order-entitlement
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use laravel::db::Transaction;

/// DDL guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_product_review" (
    "id" serial NOT NULL,
    "store_id" varchar(36) NOT NULL DEFAULT '1',
    "seller_store_id" varchar(36),
    "product_id" varchar(36) NOT NULL,
    "customer_id" varchar(36) NOT NULL,
    "order_id" varchar(36) NOT NULL DEFAULT '',
    "customer_name" varchar(100),
    "rating" smallint NOT NULL DEFAULT 0,
    "content" text,
    "status" smallint NOT NULL DEFAULT 0,
    "approved_at" timestamp(0) without time zone,
    "reject_reason" varchar(32),
    "reject_note" varchar(255),
    "reply_content" text,
    "reply_at" timestamp(0) without time zone,
    "reply_by" varchar(36),
    "reply_store_id" varchar(36),
    "ip" varchar(45),
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    "deleted_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "idx_review_product_status" ON "gp247_product_review" ("product_id", "status")"#,
    r#"CREATE INDEX IF NOT EXISTS "idx_review_store_status" ON "gp247_product_review" ("store_id", "status")"#,
    r#"CREATE INDEX IF NOT EXISTS "idx_review_seller_status" ON "gp247_product_review" ("seller_store_id", "status")"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS "uniq_review_customer_order_product" ON "gp247_product_review" ("customer_id", "order_id", "product_id")"#,
];

/// Creates the table when it is missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
