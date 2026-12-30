//! Repeatable timing of the storefront on a generated catalog (NFR-PERF-storefront-ttfb, NFR-SCAL-large-catalog):
//! P95 of the product list, a category page, a product page and a search, in-process (no network). Ignored by default;
//! run by hand on the test database:
//! `GP247_BENCH_PRODUCTS=100000 cargo nextest run -p gp247-shop --test storefront_benchmark --run-ignored only`.
//! The catalog is created inside the test transaction and rolled back with it (rule data-safety D1).
// @aidlc-unit storefront
// @aidlc-story US-storefront-catalog-listing-scales
// @aidlc-story US-storefront-product-search-index

mod support;

use std::time::{Duration, Instant};

use laravel::db;
use laravel::testing::prelude::*;
use support::storefront::{index_ready, shop_ready};

/// Requests measured per page.
const SAMPLES: usize = 40;

/// P95 of `samples`.
fn p95(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    let at = (samples.len() * 95).div_ceil(100).saturating_sub(1);
    samples[at.min(samples.len() - 1)]
}

/// Products, one category holding a tenth of them, English texts.
async fn catalog(count: i64) {
    db::query!(
        "INSERT INTO gp247_shop_category (id, alias, parent, status, sort, store_id) VALUES ('CAT-bench', 'bench', '0', 1, 0, '1')"
    )
    .insert()
    .await
    .expect("category");
    db::query!(
        "INSERT INTO gp247_shop_category_description (category_id, lang, name) VALUES ('CAT-bench', 'en', 'Bench')"
    )
    .insert()
    .await
    .expect("category text");
    db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, kind, status, approve, store_id, price, stock, sort, created_at)
         SELECT 'PRD-b' || g, 'SKU-' || g, 'bench-' || g, 0, 1, 1, '1', (g % 500) + 1, 10, g % 7,
                CURRENT_TIMESTAMP - (g || ' seconds')::interval
         FROM generate_series(1, {count}) AS g"
    )
    .insert()
    .await
    .expect("products");
    db::query!(
        "INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
         SELECT 'PRD-b' || g, 'en', 'Cotton shirt model ' || g, '', 'Soft fabric number ' || g, ''
         FROM generate_series(1, {count}) AS g"
    )
    .insert()
    .await
    .expect("texts");
    db::query!(
        "INSERT INTO gp247_shop_product_category (product_id, category_id)
         SELECT 'PRD-b' || g, 'CAT-bench' FROM generate_series(1, {count}) AS g WHERE g % 10 = 0"
    )
    .insert()
    .await
    .expect("categories");
}

/// P95 of `SAMPLES` requests to `path` (after one warm-up).
async fn measure(app: &Application, path: &str) -> Duration {
    app.get(path).await.assert_ok();
    let mut samples = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        app.get(path).await.assert_ok();
        samples.push(started.elapsed());
    }
    p95(samples)
}

/// Prints how long each step of a two-word search takes.
async fn search_breakdown() {
    use gp247_shop::storefront::application::listing::{ListingFilter, keep_matching};
    use gp247_shop::storefront::application::product_search::{KeywordMatch, SearchMode, ranked, resolve};
    let started = Instant::now();
    let KeywordMatch::Terms(terms) = resolve("cotton shirt").await.expect("resolve") else {
        panic!("the index is ready");
    };
    let resolved = started.elapsed();
    let started = Instant::now();
    let hits = ranked(&terms, SearchMode::Storefront, "1", "en", 5000)
        .await
        .expect("ranked");
    let ranking = started.elapsed();
    let ids: Vec<String> = hits.iter().map(|hit| hit.id.clone()).collect();
    let started = Instant::now();
    let kept = keep_matching("1", "en", &ListingFilter::default(), &ids)
        .await
        .expect("keep");
    let keeping = started.elapsed();
    println!(
        "BENCH search steps: resolve={resolved:?} ranked={ranking:?} ({} hits) keep_matching={keeping:?} ({} kept)",
        hits.len(),
        kept.len()
    );
}

/// Prints the P95 of the main storefront pages on a generated catalog.
#[laravel::test(app = support::storefront::create)]
#[ignore = "benchmark: run by hand (see the module comment)"]
async fn storefront_pages_p95_on_a_generated_catalog(app: Application) {
    shop_ready().await;
    let count: i64 = std::env::var("GP247_BENCH_PRODUCTS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(10_000);
    catalog(count).await;
    let indexing = Instant::now();
    index_ready().await;
    let indexed = indexing.elapsed();
    search_breakdown().await;
    if std::env::var("GP247_BENCH_SEARCH_ONLY").is_ok() {
        return;
    }
    let list = measure(&app, "/product").await;
    let deep = measure(&app, "/product?page=50&filter_sort=price_asc").await;
    let category = measure(&app, "/category/bench").await;
    let product = measure(&app, "/product/bench-42").await;
    let search = measure(&app, "/search?keyword=cotton+shirt").await;
    println!(
        "BENCH products={count} index={indexed:?} p95: list={list:?} list_p50_price={deep:?} category={category:?} product={product:?} search={search:?}"
    );
}
