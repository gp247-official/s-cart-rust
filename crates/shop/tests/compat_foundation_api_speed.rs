//! Feature-Test: reading a long page through the API costs as many queries as a short one. And, run by hand, how long the
//! product list takes on a catalog of 10 000 products made for the measure and rolled back with the test:
//! `cargo nextest run -p gp247-shop --test compat_foundation_api_speed --run-ignored only --no-capture`.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-query-parameters
// @aidlc-story US-CMP-api-include-relations
// @aidlc-adr ADR-compat-foundation-api-resource-contract

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use api::{body, core, open_admin_api, token};
use laravel::db;
use laravel::testing::prelude::*;
use support::storefront::{create, shop_ready};

/// Requests measured per address.
const SAMPLES: usize = 60;

/// `count` products, each with a text, a category, a brand and an extra picture.
async fn catalog(count: i64) {
    shop_ready().await;
    db::query!("INSERT INTO gp247_shop_product (id, sku, alias, kind, status, approve, store_id, price, stock, sort, brand_id, created_at) SELECT 'PRD-' || g, 'SKU-' || g, 'p-' || g, 0, 1, 1, '1', (g % 500) + 1, 10, g % 7, 'BRA-' || (g % 20), LOCALTIMESTAMP(0) - (g || ' seconds')::interval FROM generate_series(1, {count}) AS g").insert().await.expect("products");
    db::query!("INSERT INTO gp247_shop_product_description (product_id, lang, name, description) SELECT 'PRD-' || g, 'en', 'Cotton shirt ' || g, 'Soft' FROM generate_series(1, {count}) AS g").insert().await.expect("texts");
    db::query!("INSERT INTO gp247_shop_product_category (product_id, category_id) SELECT 'PRD-' || g, 'CAT-' || (g % 30) FROM generate_series(1, {count}) AS g").insert().await.expect("links");
    db::query!("INSERT INTO gp247_shop_product_image (id, image, product_id) SELECT 'IMG-' || g, '/data/product/x.png', 'PRD-' || g FROM generate_series(1, {count}) AS g").insert().await.expect("pictures");
    db::query!("INSERT INTO gp247_shop_category (id, alias, parent, status, sort, store_id) SELECT 'CAT-' || g, 'c-' || g, '0', 1, 0, '1' FROM generate_series(0, 29) AS g").insert().await.expect("categories");
    db::query!("INSERT INTO gp247_shop_category_description (category_id, lang, name) SELECT 'CAT-' || g, 'en', 'Category ' || g FROM generate_series(0, 29) AS g").insert().await.expect("category texts");
    db::query!("INSERT INTO gp247_shop_brand (id, name, alias, store_id, status, sort) SELECT 'BRA-' || g, 'Brand ' || g, 'b-' || g, '1', 1, 0 FROM generate_series(0, 19) AS g").insert().await.expect("brands");
}

/// A page of a hundred products takes no more queries than a page of ten, whatever comes with them.
#[laravel::test(app = create)]
async fn a_long_page_takes_no_more_queries_than_a_short_one(app: Application) {
    catalog(120).await;
    support::admin::admin("amy", Some("administrator")).await;
    open_admin_api().await;
    let amy = token(&app, "amy").await;
    let count = Arc::new(AtomicUsize::new(0));
    let heard = Arc::clone(&count);
    db::listen(move |_| {
        heard.fetch_add(1, Ordering::SeqCst);
    });
    let mut asked = Vec::new();
    // The first round fills the caches of settings and languages.
    for size in [10, 10, 100] {
        let list = format!("/product/list?page[size]={size}&include=brand,categories,images");
        count.store(0, Ordering::SeqCst);
        let public = app.get(format!("/api/v2/front{list}")).await;
        assert_eq!(body(&public)["data"].as_array().map(Vec::len), Some(size));
        let visitor = count.swap(0, Ordering::SeqCst);
        app.get(core(&list)).token(&amy).await.assert_ok();
        asked.push((visitor, count.swap(0, Ordering::SeqCst)));
    }
    assert_eq!(asked[1], asked[2], "queries for a visitor and for an administrator");
    assert!(asked[2].0 <= 16, "{asked:?}");
}

/// Middle and 95th percentile of `samples`, in milliseconds.
fn percentiles(mut samples: Vec<Duration>) -> (f64, f64) {
    samples.sort();
    let at = |share: usize| samples[(samples.len() * share).div_ceil(100) - 1].as_secs_f64() * 1000.0;
    (at(50), at(95))
}

/// How long the lists take on 10 000 products.
#[laravel::test(app = create)]
#[ignore = "a measure to run by hand"]
async fn how_long_lists_take_on_ten_thousand_products(app: Application) {
    catalog(10_000).await;
    let database = db::default_connection().expect("the test database");
    let statistics = "ANALYZE gp247_shop_product, gp247_shop_product_description, gp247_shop_product_category";
    database.query(statistics).unprepared().await.expect("statistics");
    for path in [
        "/meta",
        "/product/list",
        "/product/list?sort=-created_at",
        "/product/list?page[size]=100&include=brand,categories,images",
        "/product/list?filter[category_id]=CAT-3&sort=price",
        "/product/list?page[number]=400",
        "/product/list?fields[product]=name,price",
        "/product/detail/PRD-77",
    ] {
        let mut samples = Vec::with_capacity(SAMPLES);
        for n in 0..SAMPLES + 5 {
            let started = Instant::now();
            app.get(format!("/api/v2/front{path}")).await.assert_ok();
            if n >= 5 {
                samples.push(started.elapsed());
            }
        }
        let (middle, p95) = percentiles(samples);
        println!("{path}: median {middle:.1} ms, P95 {p95:.1} ms");
    }
}
