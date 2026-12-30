//! Repeatable timing of SEO on a generated catalog (US-SEO-007, NFR-PERF-storefront-ttfb, NFR-SCAL-large-catalog):
//! P95 of a product page with its SEO head and structured data, and the sitemap of a large catalog in two
//! languages — time to write every file, size on disk, and P95 of serving the index and one child file. In-process
//! (no network). Ignored by default; run by hand on the test database:
//! `GP247_BENCH_PRODUCTS=100000 cargo nextest run -p gp247-shop --test seo_benchmark --run-ignored only --no-capture`.
//! The catalog is created inside the test transaction and rolled back with it (rule data-safety D1); the sitemap
//! files go to a temporary directory of the test application.
// @aidlc-unit seo
// @aidlc-story US-SEO-007
// @aidlc-story US-SEO-004

mod support;

use std::time::{Duration, Instant};

use gp247_core::kernel::StoreId;
use gp247_front::seo::application::sitemap;
use laravel::db;
use laravel::testing::prelude::*;
use support::storefront::shop_ready;

/// Requests measured per page.
const SAMPLES: usize = 40;

/// P95 of `samples`.
fn p95(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    let at = (samples.len() * 95).div_ceil(100).saturating_sub(1);
    samples[at.min(samples.len() - 1)]
}

/// Products with English and Vietnamese texts, both languages active.
async fn catalog(count: i64) {
    db::query!(
        "INSERT INTO gp247_admin_language (name, code, status, sort)
         SELECT 'Tiếng Việt', 'vi', 1, 1 WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language WHERE code = 'vi')"
    )
    .insert()
    .await
    .expect("language");
    db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code = 'vi'")
        .update()
        .await
        .expect("language on");
    db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, kind, status, approve, store_id, price, stock, sort, created_at, updated_at)
         SELECT 'PRD-s' || g, 'SKU-S' || g, 'seo-bench-' || g, 0, 1, 1, '1', (g % 500) + 1, 10, g % 7,
                CURRENT_TIMESTAMP - (g || ' seconds')::interval, CURRENT_TIMESTAMP
         FROM generate_series(1, {count}) AS g"
    )
    .insert()
    .await
    .expect("products");
    for lang in ["en", "vi"] {
        db::query!(
            "INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
             SELECT 'PRD-s' || g, {lang}, 'Cotton shirt model ' || g, '', 'Soft fabric number ' || g, ''
             FROM generate_series(1, {count}) AS g"
        )
        .insert()
        .await
        .expect("texts");
    }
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

/// `(files, bytes, name of one child file)` of the sitemap directory holding `root`.
fn written(root: &std::path::Path) -> (usize, u64, Option<String>) {
    let mut files = 0;
    let mut bytes = 0;
    let mut child = None;
    let entries = std::fs::read_dir(root.parent().expect("sitemap directory")).expect("read sitemap directory");
    for entry in entries.flatten() {
        files += 1;
        bytes += entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != sitemap::ROOT_FILE && child.is_none() {
            child = Some(name);
        }
    }
    (files, bytes, child)
}

/// Prints the P95 of a product page with its SEO head, and the cost of the sitemap of the generated catalog.
#[laravel::test(app = support::storefront::create)]
#[ignore = "benchmark: run by hand (see the module comment)"]
async fn seo_head_and_sitemap_on_a_generated_catalog(app: Application) {
    shop_ready().await;
    let count: i64 = std::env::var("GP247_BENCH_PRODUCTS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(10_000);
    catalog(count).await;
    let store = StoreId::root();

    let product = measure(&app, "/product/seo-bench-42.html").await;
    app.get("/product/seo-bench-42.html")
        .await
        .assert_ok()
        .assert_see(r#"<link rel="canonical""#)
        .assert_see("application/ld+json");

    let building = Instant::now();
    sitemap::build_all(&store).await.expect("sitemap built");
    let built = building.elapsed();
    let root = sitemap::file(&store, sitemap::ROOT_FILE)
        .await
        .expect("sitemap root")
        .expect("sitemap root exists");
    let (files, bytes, child) = written(&root);
    let index = measure(&app, "/sitemap.xml").await;
    let segment = match &child {
        Some(name) => Some(measure(&app, &format!("/{name}")).await),
        None => None,
    };
    println!(
        "BENCH seo products={count} languages=2 p95: product_page={product:?} sitemap_index={index:?} sitemap_child={segment:?} | sitemap build={built:?} files={files} bytes={bytes}"
    );
}
