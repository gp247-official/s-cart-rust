//! Test application of the ProductRating Feature-Tests (core + front + shop + the plugin on the guarded test
//! database) and fixtures: a root store in English with USD, customers who sign in through the form, products and
//! orders.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-submit-review

#![allow(dead_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gp247_core::CoreServiceProvider;
use gp247_core::compat_foundation::infrastructure::translations::seed_languages;
use gp247_core::kernel::{StoreId, UlidIdGenerator};
use gp247_core::testing::bundled::{admin_ready, set_config, switch_plugin};
use gp247_front::FrontServiceProvider;
use gp247_product_rating::{CONFIG_KEY, ProductRatingServiceProvider};
use gp247_shop::ShopServiceProvider;
use gp247_shop::storefront::infrastructure::seed::seed_storefront;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Password of every test customer.
pub const PASSWORD: &str = "Correct-horse-9";
/// A second store answering on its own domain.
pub const OTHER_STORE: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

/// The application of the tests, with storages of its own.
pub fn create() -> Application {
    configure().create()
}

/// The builder of [`create`], for tests that add providers.
pub fn configure() -> laravel::foundation::ApplicationBuilder {
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let storage = std::env::temp_dir().join("gp247-product-rating").join(format!(
        "{}-{}-{}",
        std::process::id(),
        started,
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(FrontServiceProvider);
            providers.add(ShopServiceProvider);
            providers.add(ProductRatingServiceProvider);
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
        );
    gp247_core::testing::guarded_application(admin_ready(builder), env!("CARGO_MANIFEST_DIR"))
}

/// Root store in English with USD, the texts seeded and the plugin on.
pub async fn ready() {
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
        .expect("languages");
    db::query!(
        "INSERT INTO gp247_admin_language (name, code, status, sort)
         SELECT 'English', 'en', 1, 0 WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language WHERE code = 'en')"
    )
    .insert()
    .await
    .expect("english");
    db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code = 'en'")
        .update()
        .await
        .expect("english on");
    db::query!("DELETE FROM gp247_shop_currency WHERE code = 'USD'")
        .update()
        .await
        .expect("currency");
    db::query!(
        "INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         VALUES ('US Dollar', 'USD', '$', 1, 2, 1, ',', 1, 1, 0)"
    )
    .insert()
    .await
    .expect("currency");
    seed_languages().await.expect("core texts");
    seed_storefront().await.expect("storefront texts");
    gp247_product_rating::infrastructure::seed::seed_texts()
        .await
        .expect("rating texts");
    switch_plugin(CONFIG_KEY, true).await;
}

/// Sets review setting `key` of the root store.
pub async fn setting(key: &str, value: &str) {
    set_config(&StoreId::root(), CONFIG_KEY, key, value, false).await;
}

/// An active product of `store`; returns its id.
pub async fn product_of(store: &str, alias: &str, name: &str) -> String {
    let id = format!("PRD-{alias}");
    let sku = alias.to_uppercase();
    db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, kind, status, approve, store_id, price, stock, sort, created_at)
         VALUES ({id}, {sku}, {alias}, 0, 1, 1, {store}, 10, 10, 0, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .expect("product");
    db::query!(
        "INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
         VALUES ({id}, 'en', {name}, '', '', '')"
    )
    .insert()
    .await
    .expect("product text");
    id
}

/// An active product of the root store.
pub async fn product(alias: &str, name: &str) -> String {
    product_of("1", alias, name).await
}

/// An active customer of the root store signing in with `email` and [`PASSWORD`]; returns the id.
pub async fn customer(email: &str, first_name: &str) -> String {
    let id = String::from(UlidIdGenerator.next("CUS").expect("customer id"));
    let hash = laravel::hash::make(PASSWORD).await.expect("hash").into_string();
    db::query!(
        "INSERT INTO gp247_shop_customer (id, first_name, last_name, email, password, address1, country, status, store_id, created_at, updated_at)
         VALUES ({id}, {first_name}, 'Lee', {email}, {hash}, '1 Main St', 'US', 1, '1', now(), now())"
    )
    .insert()
    .await
    .expect("customer");
    id
}

/// An order of `customer` in the root store containing `product`, with status `status`; returns its id.
pub async fn order(customer: &str, product: &str, status: i32) -> String {
    let id = String::from(UlidIdGenerator.next("ORD").expect("order id"));
    let line = String::from(UlidIdGenerator.next("ODT").expect("order line id"));
    db::query!(
        "INSERT INTO gp247_shop_order (id, customer_id, currency, exchange_rate, first_name, subtotal, total, balance, received,
             status, shipping_status, payment_status, store_id, created_at)
         VALUES ({id}, {customer}, 'USD', 1, 'Ana', 10, 10, 10, 0, {status}, 1, 1, '1', now())"
    )
    .insert()
    .await
    .expect("order");
    db::query!(
        "INSERT INTO gp247_shop_order_detail (id, order_id, product_id, name, sku, currency, price, qty, store_id, total_price)
         VALUES ({line}, {id}, {product}, 'Shirt', 'SKU', 'USD', 10, 1, '1', 10)"
    )
    .insert()
    .await
    .expect("order line");
    id
}

/// Signs in with `email` through the form; the answer carries the browser's cookies.
pub async fn signed_in(app: &Application, email: &str) -> TestResponse {
    let response = app
        .post("/customer/login")
        .form([("email", email), ("password", PASSWORD)])
        .await;
    response.assert_status(303);
    response
}

/// The product page of `alias`.
pub fn page(alias: &str) -> String {
    gp247_shop::storefront::infrastructure::routes::product_route_url(alias)
}

/// Reviews of `product`: `(customer_name, rating, status, order_id, deleted)`, oldest first.
pub async fn reviews(product: &str) -> Vec<(String, i16, i16, String, bool)> {
    db::query!(
        "SELECT COALESCE(customer_name, ''), rating, status, order_id, deleted_at IS NOT NULL
         FROM gp247_product_review WHERE product_id = {product} ORDER BY id"
    )
    .select_as::<(String, i16, i16, String, bool)>()
    .await
    .expect("reviews")
}

/// Inserts a review directly; returns its id.
pub async fn review(product: &str, customer: &str, name: &str, rating: i16, status: i16, order: &str) -> i32 {
    let id = db::query!(
        "INSERT INTO gp247_product_review (store_id, seller_store_id, product_id, customer_id, order_id, customer_name,
             rating, content, status, created_at, updated_at)
         VALUES ('1', '1', {product}, {customer}, {order}, {name}, {rating}, 'Nice shirt', {status}, now(), now())
         RETURNING id"
    )
    .insert_returning_id()
    .await
    .expect("review")
    .expect("id");
    i32::try_from(id).expect("small id")
}

/// Log lines of review `id`: `(action, reason_code, admin_id, customer_id)`.
pub async fn log_of(id: i32) -> Vec<(String, Option<String>, Option<String>, Option<String>)> {
    db::query!("SELECT action, reason_code, admin_id, customer_id FROM gp247_product_review_log WHERE review_id = {id} ORDER BY id")
        .select_as::<(String, Option<String>, Option<String>, Option<String>)>()
        .await
        .expect("log")
}
