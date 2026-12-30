//! Orders for the order Feature-Tests: an order of a store with lines of real products, readers of its status, stock,
//! history and side effects, and a plugin status hook that fails on demand.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use gp247_core::kernel::StoreId;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::hooks::HookFuture;
use gp247_shop::shop_admin::application::order::hooks::{OrderStatusHook, StatusChange, order_hooks};
use gp247_shop::shop_admin::domain::order::status::Settlement;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;

/// Root store id.
pub const ROOT: &str = "1";

/// Seeds the statuses the order services check.
pub async fn statuses() {
    gp247_shop::shop_admin::infrastructure::seed_order::seed_orders()
        .await
        .expect("seed order statuses");
}

/// Context of administrator `AU-owner` on `store`.
pub fn admin_context(store: &str) -> WriteContext {
    WriteContext::admin(StoreId::parse(store).expect("store id"), "AU-owner", store == ROOT)
}

/// Inserts a product of `store` with `stock`; returns its id.
pub async fn product(store: &str, sku: &str, stock: &str) -> String {
    let id = format!("PRD-{sku}");
    let alias = sku.to_lowercase();
    let stock = stock.parse::<Decimal>().expect("stock");
    db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, kind, status, store_id, stock, sold, price) VALUES ({id}, {sku}, {alias}, 0, 1, {store}, {stock}, 0, 100)"
    )
    .insert()
    .await
    .expect("insert product");
    id
}

/// Inserts order `id` of `store` in `status` (USD) with one line per `(product, qty, price)`; totals as the lines.
pub async fn order(store: &str, id: &str, status: i32, lines: &[(&str, &str, &str)]) -> String {
    let mut subtotal = Decimal::from(0);
    for (n, (product, qty, price)) in lines.iter().enumerate() {
        let product: &str = product;
        let qty = qty.parse::<Decimal>().expect("qty");
        let price = price.parse::<Decimal>().expect("price");
        let total = qty.clone() * &price;
        subtotal += &total;
        let line = format!("{id}-L{n}");
        db::query!(
            "INSERT INTO gp247_shop_order_detail (id, order_id, product_id, name, price, qty, total_price, sku, attribute, store_id, currency, exchange_rate)
             VALUES ({line}, {id}, {product}, 'Shirt', {price}, {qty}, {total}, 'SKU', '[]', {store}, 'USD', 1)"
        )
        .insert()
        .await
        .expect("insert order line");
    }
    db::query!(
        "INSERT INTO gp247_shop_order (id, customer_id, currency, exchange_rate, first_name, subtotal, total, balance, received, status, shipping_status, payment_status, store_id, created_at)
         VALUES ({id}, '0', 'USD', 1, 'Ann', {subtotal}, {subtotal}, {subtotal}, 0, {status}, 1, 1, {store}, LOCALTIMESTAMP(0))"
    )
    .insert()
    .await
    .expect("insert order");
    id.to_string()
}

/// `status` of order `id` (`None` when deleted).
pub async fn status(id: &str) -> Option<i32> {
    db::query!("SELECT status FROM gp247_shop_order WHERE id = {id}")
        .scalar::<i32>()
        .await
        .expect("status")
}

/// Whether the goods of order `id` are back in stock.
pub async fn stock_returned(id: &str) -> bool {
    db::query!("SELECT stock_returned_at IS NOT NULL FROM gp247_shop_order WHERE id = {id}")
        .scalar::<bool>()
        .await
        .expect("order")
        .expect("flag")
}

/// Stock and sold of product `id`.
pub async fn stock(id: &str) -> (Decimal, Decimal) {
    db::query!("SELECT COALESCE(stock, 0), COALESCE(sold, 0) FROM gp247_shop_product WHERE id = {id}")
        .select_as::<(Decimal, Decimal)>()
        .await
        .expect("product")
        .into_iter()
        .next()
        .expect("product row")
}

/// History lines of order `id`, oldest first.
pub async fn history(id: &str) -> Vec<String> {
    db::query!("SELECT content FROM gp247_shop_order_history WHERE order_id = {id} ORDER BY add_date, id")
        .select_as()
        .await
        .expect("history")
}

/// Effect rows of order `id`: `(status, failed_hooks, attempt)`, oldest first.
pub async fn effects(id: &str) -> Vec<(String, String, i32)> {
    db::query!("SELECT status, failed_hooks, attempt FROM gp247_shop_order_effect WHERE order_id = {id} ORDER BY id")
        .select_as()
        .await
        .expect("effects")
}

/// Sets `key` to `value` on `store` (`0` = GLOBAL) and drops the cached configuration.
pub async fn set_config(store: &str, key: &str, value: &str) {
    super::address::set_config(store, key, value).await;
}

/// Calls of the test hooks, per order id.
fn calls() -> &'static Mutex<HashMap<String, Vec<String>>> {
    static CALLS: OnceLock<Mutex<HashMap<String, Vec<String>>>> = OnceLock::new();
    CALLS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// What the test hooks were told about order `id`, in order (`changed 1>4`, `finished`, `unfinished`).
pub fn hook_calls(id: &str) -> Vec<String> {
    calls().lock().expect("calls").get(id).cloned().unwrap_or_default()
}

/// A plugin status hook that fails its first `failures` calls for each order (`u32::MAX`: always).
pub struct FlakyHook {
    /// Hook key.
    pub key: &'static str,
    /// Calls that fail first.
    pub failures: u32,
}

impl OrderStatusHook for FlakyHook {
    fn key(&self) -> &str {
        self.key
    }

    fn on_status_changed<'a>(&'a self, change: &'a StatusChange) -> HookFuture<'a, ()> {
        Box::pin(async move {
            let mut calls = calls().lock().expect("calls");
            let seen = calls.entry(change.order_id.clone()).or_default();
            let attempts = u32::try_from(seen.iter().filter(|c| c.starts_with(self.key)).count()).unwrap_or(u32::MAX);
            seen.push(format!("{} {}>{}", self.key, change.old, change.new));
            if attempts < self.failures {
                return Err(laravel::Error::msg(format!("{} is down", self.key)));
            }
            Ok(())
        })
    }

    fn on_settlement<'a>(&'a self, change: &'a StatusChange, settlement: Settlement) -> HookFuture<'a, ()> {
        Box::pin(async move {
            let label = match settlement {
                Settlement::Finished => "finished",
                Settlement::Unfinished => "unfinished",
            };
            calls()
                .lock()
                .expect("calls")
                .entry(change.order_id.clone())
                .or_default()
                .push(format!("{} {label}", self.key));
            Ok(())
        })
    }
}

/// Provider of a plugin registering status hooks.
pub struct HookProvider(pub Vec<(&'static str, u32)>);

impl ServiceProvider for HookProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        for (key, failures) in &self.0 {
            order_hooks(config).status_hook(Arc::new(FlakyHook {
                key,
                failures: *failures,
            }));
        }
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// Shop test application with plugin hooks `(key, failures)`.
pub fn with_hooks(hooks: Vec<(&'static str, u32)>) -> Application {
    super::configure()
        .with_providers(move |providers| {
            providers.add(HookProvider(hooks.clone()));
        })
        .create()
}
