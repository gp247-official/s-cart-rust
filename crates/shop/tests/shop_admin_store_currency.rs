//! Feature-Test: the "Website information" screen offers the shop's active currencies as the store's currency; one
//! that is off is refused, and switching a currency off while a store takes it never leaves a store on a currency
//! that is off.
// @aidlc-unit shop-admin
// @aidlc-story US-UI-009
// @aidlc-story US-SADM-005
// @aidlc-adr ADR-admin-shell-website-info-screen
// @aidlc-adr ADR-shop-admin-currency-base-invariant

mod support;

use gp247_core::admin_shell::AdminStore;
use gp247_core::admin_shell::application::store_info::{self, StoreInfoInput};
use gp247_core::admin_shell::application::store_info_fields::StoreInfoFields;
use gp247_core::kernel::StoreId;
use gp247_core::testing::{ConcurrentDatabase, assert_test_database, guarded_concurrent_application};
use gp247_shop::compat_foundation::infrastructure::currency_seed::seed_currencies;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::currency;
use gp247_shop::shop_admin::domain::currency_rules::CurrencyInput;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{create, owner};

const SCREEN: &str = "/gp247_admin/store_info";
/// A store only the race test uses.
const RACER: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9TB2";
/// A currency only the race test uses.
const RACED: &str = "QZB";

/// The storefront application on the database for competing requests.
fn create_concurrent() -> Application {
    guarded_concurrent_application(support::storefront::builder(), env!("CARGO_MANIFEST_DIR")).create()
}

/// Default currency of store `id`.
async fn currency_of(id: &str) -> Option<String> {
    db::query!("SELECT currency FROM gp247_admin_store WHERE id = {id}")
        .scalar::<String>()
        .await
        .expect("currency")
}

#[laravel::test(app = create)]
async fn the_owner_chooses_among_the_currencies_that_are_on(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    db::query!("DELETE FROM gp247_shop_currency")
        .delete()
        .await
        .expect("currencies");
    seed_currencies().await.expect("seed currencies");
    db::query!("UPDATE gp247_shop_currency SET status = 0 WHERE code = 'JPY'")
        .update()
        .await
        .unwrap();
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, language, currency) VALUES ('1', 'root', 'en', 'USD')
         ON CONFLICT (id) DO UPDATE SET currency = 'USD', language = 'en'"
    )
    .insert()
    .await
    .unwrap();

    let page = app.get(SCREEN).acting_as(&owner).await.assert_ok().assert_inertia();
    let offered: Vec<&str> = page.page().props["currencies"]
        .as_array()
        .expect("currencies")
        .iter()
        .filter_map(|choice| choice["value"].as_str())
        .collect();
    assert!(
        offered.contains(&"USD") && offered.contains(&"VND") && !offered.contains(&"JPY"),
        "{offered:?}"
    );

    for refused in ["JPY", "XXX"] {
        app.post(SCREEN)
            .acting_as(&owner)
            .json(json!({"currency": refused, "language": "en"}))
            .await
            .assert_invalid(&["currency"]);
    }
    assert_eq!(currency_of("1").await.as_deref(), Some("USD"));
    app.post(SCREEN)
        .acting_as(&owner)
        .json(json!({"currency": "VND", "language": "en"}))
        .await
        .assert_redirect();
    assert_eq!(currency_of("1").await.as_deref(), Some("VND"));
}

/// The raced currency with switch `status`.
fn raced(status: &str) -> CurrencyInput {
    CurrencyInput {
        name: "Raced".into(),
        code: RACED.into(),
        symbol: "Q".into(),
        exchange_rate: "2".into(),
        precision: "2".into(),
        symbol_first: "1".into(),
        thousands: ",".into(),
        sort: "99".into(),
        status: status.into(),
    }
}

#[laravel::test(app = create_concurrent)]
async fn a_store_never_ends_on_a_currency_switched_off_at_the_same_moment(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    let clean = async || {
        assert_test_database().await;
        db::query!("DELETE FROM gp247_admin_store WHERE id = {RACER}")
            .delete()
            .await
            .unwrap();
        db::query!("DELETE FROM gp247_shop_currency WHERE code = {RACED}")
            .delete()
            .await
            .unwrap();
    };
    clean().await;
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, language, currency) VALUES ({RACER}, 'b2d-race', 'en', 'USD')"
    )
    .insert()
    .await
    .unwrap();
    db::query!(
        "INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         VALUES ('Raced', {RACED}, 'Q', 2, 2, 1, ',', 1, 0, 99)"
    )
    .insert()
    .await
    .unwrap();
    let id = db::query!("SELECT id FROM gp247_shop_currency WHERE code = {RACED}")
        .scalar::<i32>()
        .await
        .unwrap()
        .unwrap();
    let mut bad = Vec::new();
    let mut winners = [0, 0];
    for round in 0..12 {
        db::query!("UPDATE gp247_admin_store SET currency = 'USD' WHERE id = {RACER}")
            .update()
            .await
            .unwrap();
        db::query!("UPDATE gp247_shop_currency SET status = 1 WHERE id = {id}")
            .update()
            .await
            .unwrap();
        let takes = laravel::task::spawn(async {
            let fields = laravel::resolve::<StoreInfoFields>().await.unwrap();
            let input = StoreInfoInput {
                currency: Some(RACED.into()),
                ..StoreInfoInput::default()
            };
            let scope = AdminStore::of_many(StoreId::parse(RACER).unwrap());
            store_info::save(&scope, &fields, &input).await.unwrap().is_ok()
        });
        let switches_off = laravel::task::spawn(async move {
            let context = WriteContext::admin(StoreId::root(), "AU-race", true);
            currency::save(&context, Some(id), &raced("0"), None)
                .await
                .unwrap()
                .is_ok()
        });
        let (taken, off) = (takes.await.unwrap(), switches_off.await.unwrap());
        winners[usize::from(off)] += 1;
        if taken == off {
            bad.push(format!("round {round}: taken {taken}, off {off}"));
        }
    }
    clean().await;
    assert!(
        bad.is_empty(),
        "exactly one side wins each round: {bad:?} (winners {winners:?})"
    );
}
