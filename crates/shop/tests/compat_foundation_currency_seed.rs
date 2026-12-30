//! Feature-Test: a fresh shop gets the default currencies (USD base, VND, JPY) and a site that already has
//! currencies keeps them exactly as the owner set them.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-jpy-default-currency
// @aidlc-story US-CMP-base-currency-explicit
// @aidlc-adr ADR-compat-foundation-money-decimal-base-currency

mod support;

use gp247_shop::compat_foundation::infrastructure::currency_seed::seed_currencies;
use laravel::db;
use laravel::testing::prelude::*;

/// Stored currency row, read back as text so the exact `numeric(16,6)` value is compared.
#[derive(Debug, PartialEq, Eq, db::FromRow)]
struct CurrencyRow {
    code: String,
    exchange_rate: String,
    precision: i16,
    symbol_first: i16,
    status: i16,
    is_base: i16,
    sort: i32,
}

/// Every currency of the site in display order.
async fn currencies() -> Vec<CurrencyRow> {
    db::query!(
        "SELECT code, exchange_rate::text AS exchange_rate, precision, symbol_first, status, is_base, sort
         FROM gp247_shop_currency ORDER BY sort"
    )
    .select_as()
    .await
    .expect("select currencies")
}

/// Shorthand for an expected row.
fn row(code: &str, rate: &str, precision: i16, symbol_first: i16, is_base: i16, sort: i32) -> CurrencyRow {
    CurrencyRow {
        code: code.into(),
        exchange_rate: rate.into(),
        precision,
        symbol_first,
        status: 1,
        is_base,
        sort,
    }
}

/// A fresh shop sells in USD (the only base currency), VND and Japanese yen without decimals.
#[laravel::test(app = support::create)]
async fn a_fresh_shop_offers_usd_as_base_plus_vnd_and_yen(app: Application) {
    gp247_core::testing::assert_test_database().await;
    app.command("gp247:seed-currencies")
        .await
        .assert_exit_code(0)
        .assert_error_output_contains("Added 3 currency(ies)");
    assert_eq!(
        currencies().await,
        [
            row("USD", "1.000000", 2, 1, 1, 0),
            row("VND", "20000.000000", 0, 0, 0, 1),
            row("JPY", "150.000000", 0, 1, 0, 2),
        ]
    );
}

/// Seeding again on a shop that already has currencies changes nothing the owner set.
#[laravel::test(app = support::create)]
async fn reseeding_currencies_keeps_the_owners_rates_and_choices(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    assert_eq!(seed_currencies().await.unwrap(), 3);
    db::query!("UPDATE gp247_shop_currency SET exchange_rate = 142.5, status = 0 WHERE code = 'JPY'")
        .update()
        .await
        .unwrap();
    db::query!("DELETE FROM gp247_shop_currency WHERE code = 'VND'")
        .update()
        .await
        .unwrap();

    assert_eq!(seed_currencies().await.unwrap(), 0);
    let rows = currencies().await;
    assert_eq!(
        rows.iter().map(|r| r.code.as_str()).collect::<Vec<_>>(),
        ["USD", "JPY"],
        "a deleted currency is not re-created"
    );
    assert_eq!((rows[1].exchange_rate.as_str(), rows[1].status), ("142.500000", 0));
}
