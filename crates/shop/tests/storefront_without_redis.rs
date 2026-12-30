//! Feature-Test: a shopper finds, puts in the cart and buys while the Redis of the site does not answer.
// @aidlc-unit storefront
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-story US-LW-006
// @aidlc-adr ADR-installer-deploy-redis-optional-at-runtime

mod support;

use laravel::config::cache::StoreConfig;
use laravel::testing::prelude::*;
use support::checkout::{Browser, CASH, all_orders, checkout_ready, d, stock};
use support::storefront::{ROOT, product};

/// A shop that keeps page content in a Redis nobody started.
fn redis_is_down() -> Application {
    support::checkout::configure()
        .with_env("GP247_CONTENT_CACHE", "redis")
        .with_env("REDIS_URL", "redis://127.0.0.1:1")
        // WHY: the table of the `database` store belongs to the application, not to the shop.
        .with_config(|config, _| {
            config.cache.add_store("database", StoreConfig::Memory);
        })
        .create()
}

#[laravel::test(app = redis_is_down)]
async fn a_shopper_buys_while_redis_is_down(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.get("/").await.assert_ok();
    guest.add(&mug, "1").await;
    let confirmed = guest.confirm(CASH).await;
    guest.place(&confirmed).await.assert_status(303);
    assert_eq!(all_orders().await.len(), 1);
    assert_eq!(stock(&mug).await.0, d("9"));
}
