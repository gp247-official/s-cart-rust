//! Repeatable timing of storefront pages with the delivered template and with an installed copy of it, which renders in
//! a sandbox process (NFR-PERF-storefront-ttfb): the whole request inside the application, database included, network
//! excluded. Ignored by default; run by hand on the test database, built for release:
//! `cargo nextest run --release -p s-cart --test frontend_template_dev_render_benchmark --run-ignored only --no-capture`.
//! The catalog is created inside the test transaction and rolled back with it (rule data-safety D1).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-render-process-isolation

use std::path::Path;
use std::time::{Duration, Instant};

use gp247_core::compat_foundation::infrastructure::translations::seed_languages;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::{copy_dir, install_and_activate, scratch_dir};
use laravel::db;
use laravel::testing::prelude::*;

/// Requests measured per page.
const SAMPLES: usize = 400;
/// Requests before measuring.
const WARM_UP: usize = 30;

/// The application with storages of its own and real sandbox processes.
fn create_app() -> Application {
    let storage = scratch_dir("gp247-app-render-benchmark");
    let path = |name: &str| storage.join(name).to_string_lossy().into_owned();
    app::testing::configure()
        .with_env("GP247_THEME_STORAGE", path("templates"))
        .with_env("GP247_PLUGIN_STORAGE", path("plugins"))
        .with_env("GP247_EXTENSION_STAGING", path(".staging"))
        .with_env("GP247_SEO_SITEMAP_STORAGE", path("sitemaps"))
        .with_env("GP247_SANDBOX_PROGRAM", env!("CARGO_BIN_EXE_s-cart"))
        .create()
}

/// A shop with 2 000 products.
async fn catalog() {
    seed_languages().await.expect("translations");
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template)
         VALUES ('1', 'root', 'localhost', 'en', 'USD', 1, '')
         ON CONFLICT (id) DO UPDATE SET language = 'en', currency = 'USD', template = '';
         DELETE FROM gp247_shop_currency WHERE code = 'USD';
         INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         VALUES ('US Dollar', 'USD', '$', 1, 2, 1, ',', 1, 1, 0);
         INSERT INTO gp247_shop_product (id, sku, alias, kind, status, approve, store_id, price, stock, sort, created_at)
         SELECT 'PRD-r' || g, 'SKU-R' || g, 'render-bench-' || g, 0, 1, 1, '1', g % 500 + 1, 10, 0, CURRENT_TIMESTAMP
         FROM generate_series(1, 2000) AS g;
         INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
         SELECT 'PRD-r' || g, 'en', 'Cotton shirt model ' || g, '', 'Soft fabric number ' || g, ''
         FROM generate_series(1, 2000) AS g;
         ANALYZE gp247_shop_product;"
    )
    .unprepared()
    .await
    .expect("catalog");
}

/// Prints median and P95 of `path`.
async fn measure(app: &Application, template: &str, path: &str) {
    for _ in 0..WARM_UP {
        app.get(path).await.assert_ok();
    }
    let mut samples: Vec<Duration> = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        app.get(path).await.assert_ok();
        samples.push(started.elapsed());
    }
    samples.sort();
    let at = |share: usize| samples[samples.len() * share / 100];
    println!("BENCH {template:<9} {path:<24} p50={:?} p95={:?}", at(50), at(95));
}

/// Prints how long the main pages take with the delivered template, then with an installed copy of it.
#[laravel::test(app = create_app)]
#[ignore = "benchmark: run by hand (see the module comment)"]
async fn storefront_pages_with_a_delivered_and_an_installed_template(app: Application) {
    assert_test_database().await;
    catalog().await;
    let pages = ["/product", "/product/render-bench-42"];
    for _ in 0..2 {
        for page in pages {
            measure(&app, "delivered", page).await;
        }
    }
    let copy = scratch_dir("gp247-app-render-copy").join("GP247Front");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("templates/GP247Front"),
        &copy,
    );
    install_and_activate(&copy).await.expect("installed");
    for _ in 0..2 {
        for page in pages {
            measure(&app, "installed", page).await;
        }
    }
}
