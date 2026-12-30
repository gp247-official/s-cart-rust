//! Feature-Test: shoppers switch the display currency; prices always use the currency's own decimals.
// @aidlc-unit storefront
// @aidlc-story US-storefront-currency-display-precision
// @aidlc-adr ADR-storefront-screen-context-contributors
// @aidlc-adr ADR-storefront-interaction-endpoints

mod support;

use laravel::testing::prelude::*;
use support::storefront::{ROOT, product, shop_ready};

/// Switching to VND shows prices without decimals; back to USD shows two decimals.
#[laravel::test(app = support::storefront::create)]
async fn switching_to_vnd_shows_prices_without_decimals(app: Application) {
    shop_ready().await;
    product(ROOT, "hat", "Hat", "12.34").await;
    app.get("/product").await.assert_ok().assert_see("$12.34");
    let switched = app
        .get("/currency/VND")
        .header("referer", "http://localhost/product")
        .await;
    switched.assert_status(303).assert_header("location", "/product");
    let page = app.get("/product").with_cookies_from(&switched).await;
    page.assert_ok()
        .assert_see("308.500")
        .assert_dont_see("308.500,00")
        .assert_dont_see("$12.34");
    let back = app.get("/currency/usd").with_cookies_from(&page).await;
    back.assert_status(303);
    app.get("/product")
        .with_cookies_from(&back)
        .await
        .assert_ok()
        .assert_see("$12.34");
}

/// An inactive currency changes nothing, and the switch never sends the shopper to another site.
#[laravel::test(app = support::storefront::create)]
async fn an_inactive_currency_is_ignored_and_the_switch_stays_on_site(app: Application) {
    shop_ready().await;
    product(ROOT, "hat", "Hat", "12.34").await;
    let switched = app
        .get("/currency/EUR")
        .header("referer", "https://evil.example/phish")
        .await;
    switched.assert_status(303).assert_header("location", "/");
    app.get("/product")
        .with_cookies_from(&switched)
        .await
        .assert_ok()
        .assert_see("$12.34");
}
