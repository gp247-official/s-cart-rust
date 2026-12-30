//! Creates `gp247_shop_product` with the same columns and indexes as S-Cart PHP (ADR-compat-foundation-postgres-schema-parity).
//!
//! Generated from the PHP schema snapshot (`crates/core/resources/schema/php_schema.json`); edit through a new
//! migration, never in place once released. Forward-only: there is no down migration (irreversible).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use laravel::db::Transaction;

/// DDL for the table and its indexes; every statement is guarded with `IF NOT EXISTS`.
const STATEMENTS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS "gp247_shop_product" (
    "id" varchar(36) NOT NULL,
    "sku" varchar(50) NOT NULL,
    "upc" varchar(20),
    "ean" varchar(20),
    "jan" varchar(20),
    "isbn" varchar(20),
    "mpn" varchar(64),
    "image" varchar(255),
    "brand_id" varchar(36) DEFAULT '0',
    "supplier_id" varchar(36) DEFAULT '0',
    "price" numeric(15,2) DEFAULT 0.00,
    "cost" numeric(15,2) DEFAULT 0.00,
    "stock" numeric(15,2) DEFAULT 0.00,
    "sold" numeric(15,2) DEFAULT 0.00,
    "minimum" numeric(15,2) DEFAULT 0.00,
    "weight_class" varchar(255),
    "weight" numeric(15,2) DEFAULT 0.00,
    "length_class" varchar(255),
    "length" numeric(15,2) DEFAULT 0.00,
    "width" numeric(15,2) DEFAULT 0.00,
    "height" numeric(15,2) DEFAULT 0.00,
    "kind" smallint DEFAULT 0,
    "product_type" varchar(50) DEFAULT 'physical',
    "tax_id" varchar(50) DEFAULT '0',
    "status" smallint NOT NULL DEFAULT 0,
    "approve" smallint NOT NULL DEFAULT 1,
    "sort" integer NOT NULL DEFAULT 0,
    "view" integer NOT NULL DEFAULT 0,
    "alias" varchar(120) NOT NULL,
    "date_lastview" timestamp(0) without time zone,
    "date_available" date,
    "store_id" varchar(36) NOT NULL DEFAULT '1',
    "created_at" timestamp(0) without time zone,
    "updated_at" timestamp(0) without time zone,
    PRIMARY KEY ("id")
)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_alias_index" ON "gp247_shop_product" ("alias")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_approve_index" ON "gp247_shop_product" ("approve")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_brand_id_index" ON "gp247_shop_product" ("brand_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_kind_index" ON "gp247_shop_product" ("kind")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_listing_new_index" ON "gp247_shop_product" ("status", "approve", "created_at" DESC NULLS LAST, "sort")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_listing_sort_index" ON "gp247_shop_product" ("status", "approve", "sort", "created_at" DESC NULLS LAST)"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_product_type_index" ON "gp247_shop_product" ("product_type")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_sku_index" ON "gp247_shop_product" ("sku")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_status_index" ON "gp247_shop_product" ("status")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_store_id_index" ON "gp247_shop_product" ("store_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_supplier_id_index" ON "gp247_shop_product" ("supplier_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_tax_id_index" ON "gp247_shop_product" ("tax_id")"#,
    r#"CREATE INDEX IF NOT EXISTS "gp247_shop_product_updated_at_index" ON "gp247_shop_product" ("updated_at")"#
];

/// Creates the table and its indexes when they are missing.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    gp247_core::schema::apply_statements(tx, STATEMENTS).await
}
