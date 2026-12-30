//! Feature-Test: the sitemap of a store too large for one file, and of a store with the language in its
//! addresses — an index naming child files that are served by name, nothing served for a name the store does not
//! have, and each address listed with its alternates in every language.
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-003
// @aidlc-story US-SEO-store-single-owner-sitemap
// @aidlc-story US-PLG-007
// @aidlc-adr ADR-seo-sitemap-build

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::kernel::StoreId;
use gp247_front::seo::application::registry::{SeoFuture, SitemapItem, SitemapQuery, SitemapSource, seo_extensions};
use gp247_front::seo::application::sitemap::{ROOT_FILE, directory, group};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use support::seo::{root_store, setting};

/// Test application with the language in storefront URLs.
fn create_with_language_urls() -> Application {
    support::configure().with_env("GP247_SEO_LANG", "true").create()
}

/// Adds `count` shown pages of the root store with English texts.
async fn many_pages(count: i64) {
    db::query!(
        "INSERT INTO gp247_front_page (id, image, alias, status, store_id, updated_at)
         SELECT 'PAG-BIG-' || g, '', 'big-zz-' || g, 1, '1', '2026-12-01 10:00:00' FROM generate_series(1, {count}) AS g"
    )
    .insert()
    .await
    .expect("insert pages");
    db::query!(
        "INSERT INTO gp247_front_page_description (page_id, lang, name, keyword, description, content)
         SELECT 'PAG-BIG-' || g, 'en', 'Big page ' || g, '', '', '' FROM generate_series(1, {count}) AS g"
    )
    .insert()
    .await
    .expect("insert page texts");
}

/// A store with more addresses than one sitemap file may hold answers `/sitemap.xml` with an index of child
/// files; each child lists its part of the addresses, and a child name the store does not have is not found.
#[laravel::test(app = support::create)]
async fn a_large_store_gets_a_sitemap_index_with_child_files(app: Application) {
    root_store().await;
    many_pages(50_001).await;
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_see("<sitemapindex")
        .assert_see("<loc>http://localhost/sitemap-pages-1.xml</loc>")
        .assert_see("<loc>http://localhost/sitemap-pages-2.xml</loc>")
        .assert_dont_see("big-zz-1.html");
    app.get("/sitemap-pages-1.xml")
        .await
        .assert_ok()
        .assert_header("content-type", "application/xml; charset=UTF-8")
        .assert_see("<urlset")
        .assert_see("<loc>http://localhost/big-zz-");
    app.get("/sitemap-pages-2.xml").await.assert_ok().assert_see("<urlset");
    app.get("/sitemap-pages-3.xml").await.assert_status(404);
    app.get("/sitemap-pages-01.xml").await.assert_status(404);
    app.get("/sitemap-nosuch-1.xml").await.assert_status(404);
}

/// A small store has no child files at all: its addresses are in `/sitemap.xml` itself.
#[laravel::test(app = support::create)]
async fn a_small_store_has_one_sitemap_file(app: Application) {
    root_store().await;
    many_pages(3).await;
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_see("<urlset")
        .assert_see("<loc>http://localhost/big-zz-2.html</loc>")
        .assert_dont_see("<sitemapindex");
    app.get("/sitemap-pages-1.xml").await.assert_status(404);
}

/// With the language in the addresses, every page is listed once per language with links to its other
/// languages and the store's language as the default.
#[laravel::test(app = create_with_language_urls)]
async fn a_multilingual_sitemap_lists_each_language_with_its_alternates(app: Application) {
    root_store().await;
    for (code, name) in [("en", "English"), ("vi", "Tiếng Việt")] {
        db::query!(
            "INSERT INTO gp247_admin_language (name, code, status, sort) VALUES ({name}, {code}, 1, 0)
             ON CONFLICT DO NOTHING"
        )
        .insert()
        .await
        .expect("insert language");
        db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code = {code}")
            .update()
            .await
            .expect("activate language");
    }
    many_pages(1).await;
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_see("<loc>http://localhost/en/big-zz-1.html</loc>")
        .assert_see("<loc>http://localhost/vi/big-zz-1.html</loc>")
        .assert_see(r#"<xhtml:link rel="alternate" hreflang="vi" href="http://localhost/vi/big-zz-1.html"/>"#)
        .assert_see(r#"<xhtml:link rel="alternate" hreflang="x-default" href="http://localhost/en/big-zz-1.html"/>"#);
}

/// Whether the source of the plugin below breaks down after its first thousand addresses.
static BREAKS_DOWN: AtomicBool = AtomicBool::new(false);

/// Whether that source cannot even say how many addresses it has.
static CANNOT_COUNT: AtomicBool = AtomicBool::new(false);

/// Addresses of a plugin: 1,200 of them.
struct Recipes;

impl SitemapSource for Recipes {
    fn localized(&self) -> bool {
        false
    }

    fn count<'a>(&'a self, _query: &'a SitemapQuery) -> SeoFuture<'a, u64> {
        Box::pin(async {
            if CANNOT_COUNT.load(Ordering::Relaxed) {
                return Err(laravel::Error::msg("the table of the plugin is gone"));
            }
            Ok(1_200)
        })
    }

    fn batch<'a>(
        &'a self,
        _query: &'a SitemapQuery,
        after: Option<&'a str>,
        _skip: u64,
        limit: u64,
    ) -> SeoFuture<'a, Vec<SitemapItem>> {
        Box::pin(async move {
            let from: u64 = after.map_or(0, |key| key.parse().expect("a number"));
            if from > 0 && BREAKS_DOWN.load(Ordering::Relaxed) {
                return Err(laravel::Error::msg("the table of the plugin is gone"));
            }
            Ok((from + 1..=(from + limit).min(1_200))
                .map(|number| SitemapItem {
                    key: number.to_string(),
                    url: format!("http://localhost/recipes/{number}"),
                    alias: format!("recipe-{number}"),
                    localized: false,
                    suffixed: false,
                    lastmod: None,
                    changefreq: None,
                    priority: None,
                })
                .collect())
        })
    }
}

/// The plugin.
struct RecipesProvider;

impl ServiceProvider for RecipesProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        seo_extensions(config).sitemap_source("recipes", "Recipes", "seo.sitemap_recipes", Arc::new(Recipes));
    }

    fn register(&self, _app: &mut Registrar) {}
}

fn create_with_a_plugin() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(RecipesProvider);
        })
        .create()
}

/// A plugin that breaks down halfway takes only its own addresses out of the sitemap, all of them, and they come back by
/// themselves once it works again.
#[laravel::test(app = create_with_a_plugin)]
async fn a_plugin_that_breaks_down_does_not_take_the_sitemap_with_it(app: Application) {
    root_store().await;
    many_pages(3).await;
    BREAKS_DOWN.store(true, Ordering::Relaxed);
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_see("<loc>http://localhost/big-zz-2.html</loc>")
        .assert_see("</urlset>")
        .assert_dont_see("/recipes/");

    BREAKS_DOWN.store(false, Ordering::Relaxed);
    app.get("/sitemap.xml").await.assert_ok().assert_dont_see("/recipes/");
    let store = StoreId::root();
    let version = CacheStoreVersion.current(&group(&store)).await.unwrap_or_default();
    let note = directory(&store, version).join(format!("{ROOT_FILE}.incomplete"));
    std::fs::File::options()
        .write(true)
        .open(note)
        .expect("noted as incomplete")
        .set_modified(SystemTime::now() - Duration::from_secs(601))
        .expect("ten minutes ago");
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_see("<loc>http://localhost/big-zz-2.html</loc>")
        .assert_see("<loc>http://localhost/recipes/1200</loc>");
}

/// A sitemap without any address because its sources failed is an error, not an empty sitemap: search engines would take
/// that for a site without pages.
#[laravel::test(app = create_with_a_plugin)]
async fn a_sitemap_whose_sources_all_failed_is_not_served_as_empty(app: Application) {
    root_store().await;
    // The pages always list the home page, so they are switched off.
    setting("seo_config", "seo.sitemap_include_pages", "0").await;
    CANNOT_COUNT.store(true, Ordering::Relaxed);
    app.get("/sitemap.xml").await.assert_status(500);

    CANNOT_COUNT.store(false, Ordering::Relaxed);
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_see("<loc>http://localhost/recipes/1200</loc>");
}
