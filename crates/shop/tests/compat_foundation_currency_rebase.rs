//! Feature-Test: changing the base currency keeps every price the customer sees the same, and a refused
//! change leaves prices and rates untouched.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-base-currency-explicit
// @aidlc-adr ADR-compat-foundation-money-decimal-base-currency

mod support;

use gp247_shop::compat_foundation::application::currency_rebase::rebase;
use gp247_shop::compat_foundation::infrastructure::currency_seed::seed_currencies;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;

/// Decimal from text.
fn d(text: &str) -> Decimal {
    text.parse().expect("decimal")
}

/// Default currencies (USD base, VND 20 000, JPY 150) and one product priced 10 USD with a 2 USD
/// option and an 8 USD promotion (rolled back with the test).
async fn shop() {
    gp247_core::testing::assert_test_database().await;
    assert_eq!(seed_currencies().await.unwrap(), 3);
    db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, price, cost, status) VALUES ('P-1', 'P-1', 'p-1', 10, 6, 1)"
    )
    .insert()
    .await
    .expect("insert product");
    db::query!("INSERT INTO gp247_shop_product_attribute (name, attribute_group_id, product_id, add_price) VALUES ('Large', 1, 'P-1', 2)")
        .insert()
        .await
        .expect("insert option");
    db::query!("INSERT INTO gp247_shop_product_promotion (product_id, price_promotion) VALUES ('P-1', 8)")
        .insert()
        .await
        .expect("insert promotion");
}

/// Price, option and promotion of the product, as stored.
async fn amounts() -> (Decimal, Decimal, Decimal) {
    let (price,): (Decimal,) = db::query!("SELECT price FROM gp247_shop_product WHERE id = 'P-1'")
        .select_one_as()
        .await
        .unwrap()
        .unwrap();
    let (option,): (Decimal,) =
        db::query!("SELECT add_price FROM gp247_shop_product_attribute WHERE product_id = 'P-1'")
            .select_one_as()
            .await
            .unwrap()
            .unwrap();
    let (promotion,): (Decimal,) =
        db::query!("SELECT price_promotion FROM gp247_shop_product_promotion WHERE product_id = 'P-1'")
            .select_one_as()
            .await
            .unwrap()
            .unwrap();
    (price, option, promotion)
}

/// Rate and base flag of a currency.
async fn currency(code: &str) -> (Decimal, i16) {
    db::query!("SELECT exchange_rate, is_base FROM gp247_shop_currency WHERE code = {code}")
        .select_one_as()
        .await
        .unwrap()
        .unwrap()
}

/// What a customer pays for each amount in `code`, rounded to two places.
async fn seen_in(code: &str) -> [String; 3] {
    let (rate, _) = currency(code).await;
    let (price, option, promotion) = amounts().await;
    [price, option, promotion].map(|v| gp247_core::kernel::round_half_away(&(&v * &rate), 2).to_string())
}

/// Moving the base from USD to VND multiplies stored prices by 20 000 and divides every rate by it,
/// so the product costs the same in USD, VND and yen before and after.
#[laravel::test(app = support::create)]
async fn changing_the_base_currency_keeps_every_displayed_price(_app: Application) {
    shop().await;
    let before = [seen_in("USD").await, seen_in("VND").await, seen_in("JPY").await];

    rebase("VND", &d("0.00005")).await.unwrap();

    assert_eq!(currency("VND").await, (d("1"), 1));
    assert_eq!(currency("USD").await, (d("0.00005"), 0));
    assert_eq!(currency("JPY").await, (d("0.0075"), 0));
    assert_eq!(amounts().await, (d("200000"), d("40000"), d("160000")));
    let after = [seen_in("USD").await, seen_in("VND").await, seen_in("JPY").await];
    assert_eq!(after, before);
}

/// The current base, an inactive currency, an unknown code or a missing outgoing rate are refused and
/// change nothing.
#[laravel::test(app = support::create)]
async fn a_refused_base_change_leaves_prices_and_rates_untouched(_app: Application) {
    shop().await;
    db::query!("UPDATE gp247_shop_currency SET status = 0 WHERE code = 'JPY'")
        .update()
        .await
        .unwrap();

    assert!(rebase("USD", &d("1")).await.is_err(), "already the base");
    assert!(rebase("JPY", &d("0.0066")).await.is_err(), "inactive");
    assert!(rebase("EUR", &d("1.1")).await.is_err(), "unknown");
    assert!(rebase("VND", &d("1")).await.is_err(), "outgoing base needs a real rate");

    assert_eq!(amounts().await, (d("10"), d("2"), d("8")));
    assert_eq!(currency("USD").await, (d("1"), 1));
    assert_eq!(currency("VND").await, (d("20000"), 0));
}

/// Submitting the same base change twice applies it once: the second request finds VND already the base.
#[laravel::test(app = support::create)]
async fn submitting_the_same_base_change_twice_applies_it_once(_app: Application) {
    shop().await;
    rebase("VND", &d("0.00005")).await.unwrap();

    assert!(rebase("VND", &d("0.00005")).await.is_err(), "second submit refused");
    assert_eq!(amounts().await, (d("200000"), d("40000"), d("160000")));
    assert_eq!(currency("JPY").await, (d("0.0075"), 0));
}

/// A rate that would round to zero in its six stored decimals stops the change and leaves everything as it was.
#[laravel::test(app = support::create)]
async fn a_base_change_that_would_round_a_rate_to_zero_is_refused(_app: Application) {
    shop().await;
    db::query!(
        "INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, status) VALUES ('Gold', 'XAU', 'XAU', 0.0005, 1)"
    )
    .insert()
    .await
    .unwrap();

    let error = rebase("VND", &d("0.00005")).await.unwrap_err();
    assert!(format!("{error:?}").contains("round to zero"), "{error:?}");
    assert_eq!(amounts().await, (d("10"), d("2"), d("8")));
    assert_eq!(currency("XAU").await, (d("0.0005"), 0));
    assert_eq!(currency("USD").await, (d("1"), 1));
}

/// Two currencies marked as base is a broken invariant; the change is refused instead of picking one.
#[laravel::test(app = support::create)]
async fn a_base_change_is_refused_while_two_currencies_claim_to_be_the_base(_app: Application) {
    shop().await;
    db::query!("UPDATE gp247_shop_currency SET is_base = 1 WHERE code = 'JPY'")
        .update()
        .await
        .unwrap();

    let error = rebase("VND", &d("0.00005")).await.unwrap_err();
    assert!(format!("{error:?}").contains("more than one base"), "{error:?}");
    assert_eq!(amounts().await, (d("10"), d("2"), d("8")));
}
