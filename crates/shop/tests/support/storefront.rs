//! Storefront test application (core + front + shop on the guarded test database) and catalog fixtures: a root
//! store with English, USD (base) and VND, sale settings on, and products with texts, prices and links.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gp247_core::CoreServiceProvider;
use gp247_front::FrontServiceProvider;
use gp247_shop::ShopServiceProvider;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;

static STORAGE_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Store answering on `localhost`.
pub const ROOT: &str = "1";
/// A second store answering on its own domain.
pub const VENDOR: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";
/// Domain of [`VENDOR`].
pub const VENDOR_DOMAIN: &str = "vendor.example.com";

/// Builds the storefront application with an empty template storage of its own.
pub fn builder() -> ApplicationBuilder {
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let storage = std::env::temp_dir().join("gp247-shop-storefront").join(format!(
        "{}-{}-{}",
        std::process::id(),
        started,
        STORAGE_COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(FrontServiceProvider);
            providers.add(ShopServiceProvider);
        })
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
}

/// The storefront application on the guarded test database, refreshed per test.
pub fn configure() -> ApplicationBuilder {
    gp247_core::testing::guarded_application(builder(), env!("CARGO_MANIFEST_DIR"))
}

/// One isolated application per test.
pub fn create() -> Application {
    configure().create()
}

/// Root store, English active, USD (base, 2 decimals) and VND (25 000, no decimals), sale settings on.
pub async fn shop_ready() {
    gp247_core::testing::assert_test_database().await;
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template)
         VALUES ('1', 'root', 'localhost', 'en', 'USD', 1, '')
         ON CONFLICT (id) DO UPDATE SET language = 'en', currency = 'USD', template = ''"
    )
    .insert()
    .await
    .expect("root store");
    db::query!("UPDATE gp247_admin_language SET status = 0")
        .update()
        .await
        .expect("languages off");
    db::query!("INSERT INTO gp247_admin_language (name, code, status, sort) SELECT 'English', 'en', 1, 0 WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language WHERE code = 'en')")
        .insert()
        .await
        .expect("english");
    db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code = 'en'")
        .update()
        .await
        .expect("english on");
    db::query!("DELETE FROM gp247_shop_currency WHERE code IN ('USD', 'VND')")
        .update()
        .await
        .expect("currencies");
    db::query!(
        "INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         VALUES ('US Dollar', 'USD', '$', 1, 2, 1, ',', 1, 1, 0), ('Dong', 'VND', 'đ', 25000, 0, 0, '.', 1, 0, 1)"
    )
    .insert()
    .await
    .expect("currencies");
    for (key, value) in [
        ("product_price", "1"),
        ("product_stock", "1"),
        ("product_buy_out_of_stock", "0"),
        ("product_display_out_of_stock", "1"),
        ("product_tags", "1"),
        ("product_preorder", "0"),
        ("product_list", "4"),
    ] {
        db::query!("DELETE FROM gp247_admin_config WHERE key = {key} AND store_id = '1'")
            .update()
            .await
            .expect("config");
        db::query!("INSERT INTO gp247_admin_config (code, key, value, security, store_id) VALUES ('product_config', {key}, {value}, 0, '1')")
            .insert()
            .await
            .expect("config");
    }
}

/// Sets shop setting `key` of the root store.
pub async fn setting(key: &str, value: &str) {
    db::query!("DELETE FROM gp247_admin_config WHERE key = {key} AND store_id = '1'")
        .update()
        .await
        .expect("config");
    db::query!("INSERT INTO gp247_admin_config (code, key, value, security, store_id) VALUES ('product_config', {key}, {value}, 0, '1')")
        .insert()
        .await
        .expect("config");
    let config =
        laravel::resolve::<gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository>()
            .await
            .expect("config repository");
    config
        .invalidate(&gp247_core::kernel::StoreId::root())
        .await
        .expect("config cache");
}

/// A store on [`VENDOR_DOMAIN`].
pub async fn vendor_store() {
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template)
         VALUES ({VENDOR}, 'vendor', {VENDOR_DOMAIN}, 'en', 'USD', 1, '') ON CONFLICT (id) DO NOTHING"
    )
    .insert()
    .await
    .expect("vendor store");
}

/// An active product of `store` with English texts; returns its id (`PRD-<alias>`).
pub async fn product(store: &str, alias: &str, name: &str, price: &str) -> String {
    product_with(store, alias, name, price, "", 10).await
}

/// An active product with a description and stock.
pub async fn product_with(store: &str, alias: &str, name: &str, price: &str, description: &str, stock: i32) -> String {
    let id = format!("PRD-{alias}");
    let sku = alias.to_uppercase();
    let price: laravel::numeric::Decimal = price.parse().expect("price");
    db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, kind, status, approve, store_id, price, stock, sort, created_at)
         VALUES ({id}, {sku}, {alias}, 0, 1, 1, {store}, {price}, {stock}, 0, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .expect("insert product");
    db::query!(
        "INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
         VALUES ({id}, 'en', {name}, '', {description}, '')"
    )
    .insert()
    .await
    .expect("insert product text");
    id
}

/// Puts `product` in `category`.
pub async fn in_category(product: &str, category: &str) {
    db::query!("INSERT INTO gp247_shop_product_category (product_id, category_id) VALUES ({product}, {category})")
        .insert()
        .await
        .expect("product category");
}

/// A category of `store` named `name` (English), under `parent` (`'0'` at the top).
pub async fn category(store: &str, alias: &str, name: &str, parent: &str) -> String {
    let id = format!("CAT-{alias}");
    db::query!("INSERT INTO gp247_shop_category (id, alias, parent, status, sort, store_id) VALUES ({id}, {alias}, {parent}, 1, 0, {store})")
        .insert()
        .await
        .expect("insert category");
    db::query!("INSERT INTO gp247_shop_category_description (category_id, lang, name) VALUES ({id}, 'en', {name})")
        .insert()
        .await
        .expect("insert category text");
    id
}

/// A brand of `store`.
pub async fn brand(store: &str, alias: &str, name: &str) -> String {
    let id = format!("BRA-{alias}");
    db::query!("INSERT INTO gp247_shop_brand (id, name, alias, store_id, status, sort) VALUES ({id}, {name}, {alias}, {store}, 1, 0)")
        .insert()
        .await
        .expect("insert brand");
    id
}

/// Gives `product` brand `brand`.
pub async fn with_brand(product: &str, brand: &str) {
    db::query!("UPDATE gp247_shop_product SET brand_id = {brand} WHERE id = {product}")
        .update()
        .await
        .expect("brand");
}

/// A running promotion price for `product`.
pub async fn promotion(product: &str, price: &str) {
    let price: laravel::numeric::Decimal = price.parse().expect("price");
    db::query!(
        "INSERT INTO gp247_shop_product_promotion (product_id, price_promotion, status_promotion) VALUES ({product}, {price}, 1)"
    )
    .insert()
    .await
    .expect("promotion");
}

/// An attribute group of `store`; returns its id.
pub async fn attribute_group(store: &str, name: &str) -> String {
    db::query!("INSERT INTO gp247_shop_attribute_group (name, type, status, store_id) VALUES ({name}, 'select', 1, {store}) RETURNING id::text")
        .scalar::<String>()
        .await
        .expect("group")
        .expect("group id")
}

/// An option of `product` in `group` with add-on price `add`; returns its id.
pub async fn option(product: &str, group: &str, name: &str, add: &str) -> String {
    let add: laravel::numeric::Decimal = add.parse().expect("add price");
    let group: i32 = group.parse().expect("group id");
    db::query!(
        "INSERT INTO gp247_shop_product_attribute (name, attribute_group_id, product_id, add_price, sort, status)
         VALUES ({name}, {group}, {product}, {add}, 0, 1) RETURNING id::text"
    )
    .scalar::<String>()
    .await
    .expect("option")
    .expect("option id")
}

/// A tag of `store` carried by `products`.
pub async fn tag(store: &str, alias: &str, products: &[&str]) {
    let id = db::query!("INSERT INTO gp247_shop_product_tag (name, alias, status, sort, store_id) VALUES ({alias}, {alias}, 1, 0, {store}) RETURNING id")
        .scalar::<i32>()
        .await
        .expect("tag")
        .expect("tag id");
    for &product in products {
        db::query!("INSERT INTO gp247_shop_product_tag_pivot (product_id, tag_id) VALUES ({product}, {id})")
            .insert()
            .await
            .expect("tag pivot");
    }
}

/// Builds the search index of every product and marks it ready.
pub async fn index_ready() {
    let ids = db::query!("SELECT id FROM gp247_shop_product")
        .select_as::<String>()
        .await
        .expect("ids");
    gp247_shop::storefront::application::search_index::index_products(&ids)
        .await
        .expect("index");
    gp247_shop::storefront::application::search_index::refresh_statistics()
        .await
        .expect("analyze");
    gp247_shop::storefront::application::search_state::put(
        gp247_shop::storefront::application::search_state::KEY_STATE,
        Some("ready"),
    )
    .await
    .expect("ready");
}
