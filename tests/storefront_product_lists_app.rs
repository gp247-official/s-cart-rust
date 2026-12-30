//! Feature-Test (app level): with the GP247Front template S-Cart ships, the wish list and comparison pages render in
//! the template's layout from the base screens, and the template's own product cards carry the list buttons.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-LW-004
// @aidlc-adr ADR-storefront-product-list-screens

use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::scratch_dir;
use laravel::db;
use laravel::testing::prelude::*;

/// The application with storages of its own.
fn create_app() -> Application {
    let storage = scratch_dir("gp247-app-product-lists");
    app::testing::configure()
        .with_env(
            "GP247_THEME_STORAGE",
            storage.join("templates").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_PLUGIN_STORAGE",
            storage.join("plugins").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_EXTENSION_STAGING",
            storage.join(".staging").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_SEO_SITEMAP_STORAGE",
            storage.join("sitemaps").to_string_lossy().into_owned(),
        )
        .create()
}

/// Root store in English with USD and one product, `PRD-mug`.
async fn shop_ready() {
    assert_test_database().await;
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template)
         VALUES ('1', 'root', 'localhost', 'en', 'USD', 1, '')
         ON CONFLICT (id) DO UPDATE SET language = 'en', currency = 'USD', template = '';
         UPDATE gp247_admin_language SET status = 0;
         INSERT INTO gp247_admin_language (name, code, status, sort)
         SELECT 'English', 'en', 1, 0 WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language WHERE code = 'en');
         UPDATE gp247_admin_language SET status = 1 WHERE code = 'en';
         DELETE FROM gp247_shop_currency WHERE code = 'USD';
         INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         VALUES ('US Dollar', 'USD', '$', 1, 2, 1, ',', 1, 1, 0);
         INSERT INTO gp247_shop_product (id, sku, alias, kind, status, approve, store_id, price, stock, sort, created_at)
         VALUES ('PRD-mug', 'MUG', 'mug', 0, 1, 1, '1', 5, 10, 0, CURRENT_TIMESTAMP);
         INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
         VALUES ('PRD-mug', 'en', 'Mug', '', 'A mug', '');"
    )
    .unprepared()
    .await
    .expect("shop data");
}

/// The lists render inside GP247Front, and its product cards and product page carry the list buttons.
#[laravel::test(app = create_app)]
async fn the_lists_render_inside_gp247front(app: Application) {
    shop_ready().await;
    let listing = app.get("/product").await;
    listing
        .assert_ok()
        .assert_see(r#"data-testid="gp247front-brand""#)
        .assert_see(r#"data-testid="storefront-product-wishlist-add""#)
        .assert_see(r#"data-testid="storefront-product-compare-add""#);
    let visit = app
        .post("/wishlist_add")
        .with_cookies_from(&listing)
        .form([("product_id", "PRD-mug")])
        .await;
    let visit = app
        .post("/compare_add")
        .with_cookies_from(&visit)
        .form([("product_id", "PRD-mug")])
        .await;

    app.get("/wishlist")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see(r#"data-testid="gp247front-brand""#)
        .assert_see(r#"data-testid="storefront-wishlist""#)
        .assert_see("Mug");
    app.get("/compare")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see(r#"data-testid="gp247front-brand""#)
        .assert_see(r#"data-testid="storefront-compare-product""#);
    app.get("/product/mug")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see(r#"data-testid="storefront-product-wishlist-remove""#);
}
