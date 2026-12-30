//! Feature-Test: the PostgreSQL schema built by the GP247 crates matches S-Cart PHP table by table.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-story US-CMP-store-1to1-schema
// @aidlc-story US-CMP-exchange-rate-precision
// @aidlc-story US-CMP-tax-rate-precision
// @aidlc-story US-CMP-product-type-rename
// @aidlc-story US-CMP-product-tag-schema
// @aidlc-story US-CMP-product-attribute-slug
// @aidlc-story US-CMP-checkout-token-schema
// @aidlc-story US-CMP-address-city-district-schema
// @aidlc-story US-CMP-address-ward
// @aidlc-story US-CMP-base-currency-explicit
// @aidlc-story US-CMP-store-id-string-binding
// @aidlc-story US-CMP-001
// @aidlc-story US-CMP-address-meta-schema
// @aidlc-story US-CMP-order-transaction-schema
// @aidlc-story US-CMP-product-category-lookup-index
// @aidlc-story US-CMP-product-search-index-schema
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity

use gp247_core::compat_foundation::infrastructure::schema_report::{actual_schema, compare, expected_schema};
use laravel::db;
use laravel::testing::prelude::*;

/// Column type as `information_schema` reports it, read independently of the schema report code.
#[derive(Debug, db::FromRow)]
struct ColumnType {
    data_type: String,
    char_len: Option<i32>,
    num_precision: Option<i32>,
    num_scale: Option<i32>,
    is_nullable: String,
    column_default: Option<String>,
}

/// Reads one column's type straight from `information_schema`.
async fn column(table: &str, name: &str) -> ColumnType {
    db::query!(
        "SELECT data_type::text AS data_type, character_maximum_length::int4 AS char_len,
                numeric_precision::int4 AS num_precision, numeric_scale::int4 AS num_scale,
                is_nullable::text AS is_nullable, column_default::text AS column_default
         FROM information_schema.columns
         WHERE table_schema = current_schema() AND table_name = {table} AND column_name = {name}"
    )
    .select_one_as()
    .await
    .expect("information_schema query")
    .unwrap_or_else(|| panic!("column {table}.{name} is missing"))
}

/// Reads an index definition straight from `pg_indexes`.
async fn index_definition(name: &str) -> String {
    db::query!("SELECT indexdef FROM pg_indexes WHERE schemaname = current_schema() AND indexname = {name}")
        .scalar::<String>()
        .await
        .expect("pg_indexes query")
        .unwrap_or_else(|| panic!("index {name} is missing"))
}

/// Every gp247_* table, column, type, default and index of a fresh S-Cart PHP install exists identically.
#[laravel::test]
async fn the_postgres_schema_matches_the_s_cart_php_schema_table_by_table(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let diffs = compare(&expected_schema(), &actual_schema().await.expect("read live schema"));
    assert!(
        diffs.is_empty(),
        "{} difference(s):\n{}",
        diffs.len(),
        diffs.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
    );
}

/// Money keeps two decimals, exchange rates six and tax rates four, so totals recompute exactly as in PHP.
#[laravel::test]
async fn money_rates_and_taxes_keep_their_php_precision(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let rate = column("gp247_shop_currency", "exchange_rate").await;
    assert_eq!(
        (rate.data_type.as_str(), rate.num_precision, rate.num_scale),
        ("numeric", Some(16), Some(6))
    );
    let order_rate = column("gp247_shop_order", "exchange_rate").await;
    assert_eq!((order_rate.num_precision, order_rate.num_scale), (Some(16), Some(6)));
    let tax = column("gp247_shop_order_detail", "tax_rate").await;
    assert_eq!(
        (tax.data_type.as_str(), tax.num_precision, tax.num_scale),
        ("numeric", Some(8), Some(4))
    );
    let base = column("gp247_shop_currency", "is_base").await;
    assert_eq!((base.data_type.as_str(), base.is_nullable.as_str()), ("smallint", "NO"));
}

/// Store ids are strings (`"1"`, `STO-...`), never numbers, and each row belongs to one store.
#[laravel::test]
async fn store_ids_are_stored_as_strings_on_every_row(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let store = column("gp247_admin_store", "id").await;
    assert_eq!(
        (store.data_type.as_str(), store.char_len),
        ("character varying", Some(36))
    );
    let product_store = column("gp247_shop_product", "store_id").await;
    assert_eq!(product_store.data_type, "character varying");
    assert_eq!(product_store.column_default.as_deref(), Some("'1'::character varying"));
}

/// Columns added by recent PHP releases exist: product type, attribute slug, checkout token, city/ward, tags.
#[laravel::test]
async fn columns_from_recent_php_releases_are_present(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    assert_eq!(
        column("gp247_shop_product", "product_type")
            .await
            .column_default
            .as_deref(),
        Some("'physical'::character varying")
    );
    assert_eq!(column("gp247_shop_product_attribute", "slug").await.is_nullable, "NO");
    assert_eq!(column("gp247_shop_order", "checkout_token").await.char_len, Some(64));
    assert_eq!(column("gp247_shop_customer_address", "city").await.char_len, Some(100));
    assert_eq!(column("gp247_shop_customer_address", "ward").await.char_len, Some(100));
    assert!(
        index_definition("gp247_shop_order_checkout_token_unique")
            .await
            .starts_with("CREATE UNIQUE INDEX")
    );
    assert!(
        index_definition("gp247_shop_product_tag_pivot_product_id_tag_id_unique")
            .await
            .contains("(product_id, tag_id)")
    );
}

/// Newest-first product listings use a descending index that keeps NULL dates last, as on MySQL.
#[laravel::test]
async fn product_listing_indexes_sort_newest_first_with_nulls_last(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let new_index = index_definition("gp247_shop_product_listing_new_index").await;
    assert!(
        new_index.contains("(status, approve, created_at DESC NULLS LAST, sort)"),
        "{new_index}"
    );
    let sort_index = index_definition("gp247_shop_product_listing_sort_index").await;
    assert!(
        sort_index.contains("(status, approve, sort, created_at DESC NULLS LAST)"),
        "{sort_index}"
    );
}

/// The operator's schema report finds no difference on a freshly migrated database.
#[laravel::test]
async fn the_schema_report_command_finds_no_difference_on_a_fresh_install(app: Application) {
    gp247_core::testing::assert_test_database().await;
    app.command("gp247:schema-report")
        .await
        .assert_exit_code(0)
        .assert_error_output_contains("matches S-Cart PHP");
}
