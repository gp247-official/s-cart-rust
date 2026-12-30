//! Feature-Test: the Currency screen — of the base currency only the look is edited, a currency is deleted only when no
//! rule protects it, a store's default currency stays on, only the root store writes, and changing the base keeps
//! every price after an explicit confirmation.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-CMP-base-currency-explicit
// @aidlc-story US-SADM-currency-delete-guard
// @aidlc-story US-SADM-currency-rebase-ui
// @aidlc-adr ADR-shop-admin-currency-base-invariant

mod support;

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::compat_foundation::infrastructure::currency_seed::seed_currencies;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::currency::{self, RebaseInput};
use gp247_shop::shop_admin::domain::currency_rules::CurrencyInput;
use gp247_shop::shop_admin::domain::problems::CatalogRule;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, owner};

const CURRENCIES: &str = "/gp247_admin/currency";

/// Why a form opened before the base changed is refused.
const BASE_CHANGED: CatalogRule = CatalogRule::Explained {
    key: "admin.currency.base_changed",
    count: None,
};

/// `(id, exchange_rate, status, is_base)` of currency `code`.
async fn stored(code: &str) -> Option<(i32, Decimal, i16, i16)> {
    db::query!("SELECT id, exchange_rate, status, is_base FROM gp247_shop_currency WHERE code = {code}")
        .select_one_as()
        .await
        .expect("read currency")
}

/// A decimal.
fn d(text: &str) -> Decimal {
    text.parse().expect("decimal")
}

/// The form of a euro.
fn euro() -> serde_json::Value {
    json!({
        "name": "Euro", "code": "EUR", "symbol": "€", "exchange_rate": "0.92", "precision": "2",
        "symbol_first": "1", "thousands": ",", "sort": "5", "status": "1",
    })
}

/// A fresh shop: US dollar base, dong and yen.
async fn shop() {
    assert_test_database().await;
    assert_eq!(seed_currencies().await.expect("seed currencies"), 3);
}

/// A second store whose default currency is the dong.
async fn store_showing_prices_in_dong() {
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status)
         VALUES ('STO-01JZB8C0000000000000000002', 'b8c-vn', 'b8c-vn.example.test', 'vi', 'VND', 1)"
    )
    .insert()
    .await
    .expect("insert store");
}

/// The list flags the base currency and offers the other active currencies as new base, with a suggested rate.
#[laravel::test(app = create)]
async fn the_screen_flags_the_base_and_suggests_a_rate_for_each_possible_new_base(app: Application) {
    shop().await;
    let owner = owner().await;
    let page = app.get(CURRENCIES).acting_as(&owner).await.assert_ok().assert_inertia();
    assert_shop_page(&page, "shop::setting/Currencies");
    page.equals("baseCode", "USD")
        .equals("rootStore", true)
        .has_count("rows.data", 3)
        .has_count("targets", 2);
    let targets = page.page().props["targets"].as_array().expect("targets").clone();
    let dong = targets.iter().find(|t| t["code"] == "VND").expect("dong offered");
    assert!(
        dong["suggestedRate"]
            .as_str()
            .is_some_and(|rate| rate.starts_with("0.0000"))
    );
}

/// A currency is added with its fields checked; a code used in another letter case is refused.
#[laravel::test(app = create)]
async fn an_administrator_adds_a_currency_and_a_used_code_is_refused(app: Application) {
    shop().await;
    let owner = owner().await;
    app.post(CURRENCIES)
        .acting_as(&owner)
        .json(euro())
        .await
        .assert_redirect();
    let (_, rate, status, is_base) = stored("EUR").await.expect("euro saved");
    assert_eq!(
        (rate, status, is_base),
        (d("0.92"), 1, 0),
        "a new currency is never the base"
    );

    let mut again = euro();
    again["code"] = json!("eur");
    app.post(CURRENCIES)
        .acting_as(&owner)
        .json(again)
        .await
        .assert_invalid(&["code"]);
    let mut bad = euro();
    bad["code"] = json!("CHF");
    bad["exchange_rate"] = json!("0");
    bad["precision"] = json!("12");
    app.post(CURRENCIES)
        .acting_as(&owner)
        .json(bad)
        .await
        .assert_invalid(&["exchange_rate", "precision"]);
}

/// How amounts in currency `code` look: `(name, symbol, precision, symbol_first, thousands, sort)`.
async fn look(code: &str) -> (String, String, i16, i16, String, i32) {
    db::query!(
        "SELECT name, symbol, precision::smallint, symbol_first::smallint, thousands, sort::int
         FROM gp247_shop_currency WHERE code = {code}"
    )
    .select_one_as()
    .await
    .expect("read currency")
    .expect("currency")
}

/// Of the base currency only what says how amounts look is saved. Every price is stored in it, so its code, rate and
/// status stay whatever is submitted, also when no store and no order uses it.
#[laravel::test(app = create)]
async fn only_the_look_of_the_base_currency_can_be_edited(app: Application) {
    shop().await;
    db::query!("UPDATE gp247_admin_store SET currency = 'VND'")
        .update()
        .await
        .expect("no store shows prices in it");
    let owner = owner().await;
    let (id, ..) = stored("USD").await.expect("base");
    let mut form = json!({
        "name": "American dollar", "code": "XXX", "symbol": "US$", "exchange_rate": "2", "precision": "3",
        "symbol_first": "0", "thousands": ".", "sort": "7", "status": "0", "opened_base": "USD",
    });
    app.post(format!("{CURRENCIES}/{id}"))
        .acting_as(&owner)
        .json(form.clone())
        .await
        .assert_redirect();
    let (_, rate, status, is_base) = stored("USD").await.expect("still called USD");
    assert_eq!((rate, status, is_base), (d("1"), 1, 1));
    assert_eq!(
        look("USD").await,
        ("American dollar".into(), "US$".into(), 3, 0, ".".into(), 7)
    );
    form["precision"] = json!("12");
    app.post(format!("{CURRENCIES}/{id}"))
        .acting_as(&owner)
        .json(form)
        .await
        .assert_invalid(&["precision"]);
}

/// A form that was opened on the base and is sent after another currency became the base does not bring rate 1 back.
#[laravel::test(app = create)]
async fn a_form_opened_on_the_former_base_keeps_the_rate_of_the_base_change(app: Application) {
    shop().await;
    let owner = owner().await;
    let (usd, ..) = stored("USD").await.expect("base");
    app.post(format!("{CURRENCIES}/rebase"))
        .acting_as(&owner)
        .json(json!({ "target": "VND", "old_base_rate": "0.00004", "confirmed": true }))
        .await
        .assert_redirect();
    let (_, changed, ..) = stored("USD").await.expect("former base");
    assert_ne!(changed, d("1"));
    app.post(format!("{CURRENCIES}/{usd}"))
        .acting_as(&owner)
        .json(json!({
            "name": "American dollar", "code": "USD", "symbol": "$", "exchange_rate": "1", "precision": "2",
            "symbol_first": "1", "thousands": ",", "sort": "0", "status": "1", "opened_base": "USD",
        }))
        .await
        .assert_redirect();
    let (_, rate, _, is_base) = stored("USD").await.expect("former base");
    assert_eq!((rate, is_base), (changed, 0));
    assert_eq!(look("USD").await.0, "American dollar", "its look is saved");
}

/// A form of a currency that never was the base carries a rate in units of the base it was opened with. Sent after the
/// base changed, it is refused with a reason, and the rate the base change computed stays.
#[laravel::test(app = create)]
async fn a_rate_typed_for_the_former_base_is_refused_after_the_base_change(app: Application) {
    shop().await;
    let owner = owner().await;
    let (jpy, before, ..) = stored("JPY").await.expect("jpy");
    app.post(format!("{CURRENCIES}/rebase"))
        .acting_as(&owner)
        .json(json!({ "target": "VND", "old_base_rate": "0.00004", "confirmed": true }))
        .await
        .assert_redirect();
    let (_, changed, ..) = stored("JPY").await.expect("jpy");
    assert_ne!(changed, before, "the base change converts every rate");
    let mut form = json!({
        "name": "Yen", "code": "JPY", "symbol": "¥", "exchange_rate": before.to_string(), "precision": "0",
        "symbol_first": "1", "thousands": ",", "sort": "3", "status": "1", "opened_base": "USD",
    });
    app.post(format!("{CURRENCIES}/{jpy}"))
        .acting_as(&owner)
        .json(form.clone())
        .await
        .assert_invalid(&["opened_base"]);
    assert_eq!(stored("JPY").await.map(|row| row.1), Some(changed));

    form["opened_base"] = json!("VND");
    form["exchange_rate"] = json!("0.006");
    app.post(format!("{CURRENCIES}/{jpy}"))
        .acting_as(&owner)
        .json(form)
        .await
        .assert_redirect();
    assert_eq!(
        stored("JPY").await.map(|row| row.1),
        Some(d("0.006")),
        "a form opened on the present base is saved"
    );
}

/// The dialog asks for the rate of the outgoing base. Opened before another administrator changed the base, it holds the
/// rate of a currency that is no longer the base, and that rate must not land on the present base.
#[laravel::test(app = create)]
async fn a_base_change_prepared_for_the_former_base_is_refused(app: Application) {
    shop().await;
    let owner = owner().await;
    app.post(format!("{CURRENCIES}/rebase"))
        .acting_as(&owner)
        .json(json!({ "target": "VND", "old_base_rate": "0.00004", "confirmed": true, "opened_base": "USD" }))
        .await
        .assert_redirect();
    app.post(format!("{CURRENCIES}/rebase"))
        .acting_as(&owner)
        .json(json!({ "target": "JPY", "old_base_rate": "0.0067", "confirmed": true, "opened_base": "USD" }))
        .await
        .assert_invalid(&["target"]);
    assert_eq!(stored("VND").await.map(|row| (row.1, row.3)), Some((d("1"), 1)));

    let context = WriteContext::admin(StoreId::root(), "AU-owner", true);
    let mut input = RebaseInput {
        target: "JPY".into(),
        old_base_rate: "0.0067".into(),
        confirmed: true,
        opened_base: Some("USD".into()),
    };
    let refused = currency::rebase(&context, &input)
        .await
        .expect("rebase")
        .expect_err("the rate is one of dollars");
    assert_eq!(refused[0].rule, BASE_CHANGED);
    input.opened_base = Some("VND".into());
    input.old_base_rate = "170".into();
    assert!(currency::rebase(&context, &input).await.expect("rebase").is_ok());
    assert_eq!(stored("VND").await.map(|row| (row.1, row.3)), Some((d("170"), 0)));
}

/// The two other forms that carry a rate of the former base: a new currency, and a currency that has just become the
/// base (whose rate used to be dropped without a word). Both are refused with the reason.
#[laravel::test(app = create)]
async fn no_form_opened_before_the_base_change_saves_or_drops_a_rate(app: Application) {
    shop().await;
    let owner = owner().await;
    app.post(format!("{CURRENCIES}/rebase"))
        .acting_as(&owner)
        .json(json!({ "target": "VND", "old_base_rate": "0.00004", "confirmed": true, "opened_base": "USD" }))
        .await
        .assert_redirect();
    let mut added = euro();
    added["opened_base"] = json!("USD");
    app.post(CURRENCIES)
        .acting_as(&owner)
        .json(added)
        .await
        .assert_invalid(&["opened_base"]);
    assert!(stored("EUR").await.is_none());

    let (vnd, ..) = stored("VND").await.expect("the new base");
    let before = look("VND").await;
    let context = WriteContext::admin(StoreId::root(), "AU-owner", true);
    let input = CurrencyInput {
        name: "Renamed".into(),
        code: "VND".into(),
        symbol: "₫".into(),
        exchange_rate: "26000".into(),
        precision: "0".into(),
        symbol_first: "0".into(),
        thousands: ".".into(),
        sort: "1".into(),
        status: "1".into(),
    };
    let refused = currency::save(&context, Some(vnd), &input, Some("USD"))
        .await
        .expect("save")
        .expect_err("the rate typed is not dropped in silence");
    assert_eq!(refused[0].rule, BASE_CHANGED);
    assert_eq!(look("VND").await, before, "nothing is saved");
}

/// Any other currency is edited in place: its rate, name and display change, and an unknown id is not found.
#[laravel::test(app = create)]
async fn an_administrator_changes_the_rate_of_another_currency(app: Application) {
    shop().await;
    let owner = owner().await;
    let (jpy, ..) = stored("JPY").await.expect("jpy");
    let edited = json!({
        "name": "Yen", "code": "JPY", "symbol": "¥", "exchange_rate": "151.5", "precision": "0",
        "symbol_first": "1", "thousands": ",", "sort": "3", "status": "1",
    });
    app.post(format!("{CURRENCIES}/{jpy}"))
        .acting_as(&owner)
        .json(edited.clone())
        .await
        .assert_redirect();
    let (id, rate, status, is_base) = stored("JPY").await.expect("jpy");
    assert_eq!((id, rate, status, is_base), (jpy, d("151.5"), 1, 0));
    app.post(format!("{CURRENCIES}/999999"))
        .acting_as(&owner)
        .json(edited)
        .await
        .assert_not_found();
}

/// Deleting is refused for the base, for a store's default currency and for a currency orders use; a free one goes.
#[laravel::test(app = create)]
async fn a_currency_is_deleted_only_when_nothing_depends_on_it(app: Application) {
    shop().await;
    let owner = owner().await;
    let (usd, ..) = stored("USD").await.expect("usd");
    let (vnd, ..) = stored("VND").await.expect("vnd");
    let (jpy, ..) = stored("JPY").await.expect("jpy");

    app.post(format!("{CURRENCIES}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [usd] }))
        .await
        .assert_invalid(&["ids"]);

    store_showing_prices_in_dong().await;
    app.post(format!("{CURRENCIES}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [vnd, jpy] }))
        .await
        .assert_invalid(&["ids"]);
    assert!(
        stored("JPY").await.is_some(),
        "nothing is deleted when one currency is protected"
    );

    let context = WriteContext::admin(StoreId::root(), "AU-owner", true);
    db::query!(
        "INSERT INTO gp247_shop_order (id, customer_id, currency, first_name, store_id)
         VALUES ('ODR-B8C-1', 'CUS-B8C-1', 'JPY', 'Aiko', '1')"
    )
    .insert()
    .await
    .expect("insert order");
    let refused = currency::delete(&context, &[jpy])
        .await
        .expect("delete")
        .expect_err("in use");
    assert_eq!(
        refused[0].rule,
        CatalogRule::Explained {
            key: "admin.currency.delete_blocked_in_use",
            count: None
        }
    );

    db::query!("DELETE FROM gp247_shop_order WHERE id = 'ODR-B8C-1'")
        .delete()
        .await
        .expect("remove order");
    app.post(format!("{CURRENCIES}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [jpy] }))
        .await
        .assert_redirect();
    assert!(stored("JPY").await.is_none());
}

/// The last currency left switched on stays, with that reason, even on data where the base itself is off (the
/// screens never leave it so; a shop carried over from elsewhere may be).
#[laravel::test(app = create)]
async fn the_last_active_currency_is_never_deleted(_app: Application) {
    shop().await;
    let (jpy, ..) = stored("JPY").await.expect("jpy");
    db::query!("UPDATE gp247_shop_currency SET status = CASE WHEN code = 'JPY' THEN 1 ELSE 0 END WHERE id > 0")
        .update()
        .await
        .expect("leave one currency on");
    let context = WriteContext::admin(StoreId::root(), "AU-owner", true);
    let refused = currency::delete(&context, &[jpy])
        .await
        .expect("delete")
        .expect_err("last one on");
    assert_eq!(
        refused[0].rule,
        CatalogRule::Explained {
            key: "admin.currency.delete_blocked_last_active",
            count: None
        }
    );
    assert!(stored("JPY").await.is_some());
}

/// A store's default currency cannot be switched off nor renamed.
#[laravel::test(app = create)]
async fn the_default_currency_of_a_store_stays_on(app: Application) {
    shop().await;
    let owner = owner().await;
    store_showing_prices_in_dong().await;
    let (id, ..) = stored("VND").await.expect("vnd");
    app.post(format!("{CURRENCIES}/{id}"))
        .acting_as(&owner)
        .json(json!({
            "name": "Dong", "code": "VNX", "symbol": "₫", "exchange_rate": "25000", "precision": "0",
            "symbol_first": "0", "thousands": ".", "sort": "1", "status": "0",
        }))
        .await
        .assert_invalid(&["status", "code"]);
    assert_eq!(stored("VND").await.map(|row| row.2), Some(1));
}

/// Currencies are shared by every store: an administrator of another store cannot write them.
#[laravel::test(app = create)]
async fn only_the_root_store_writes_currencies(_app: Application) {
    shop().await;
    let other = WriteContext::admin(
        StoreId::parse("STO-01JZB8C0000000000000000002").expect("store"),
        "AU-x",
        false,
    );
    let input = CurrencyInput {
        name: "Euro".into(),
        code: "EUR".into(),
        symbol: "€".into(),
        exchange_rate: "0.92".into(),
        precision: "2".into(),
        symbol_first: "1".into(),
        thousands: ",".into(),
        sort: "5".into(),
        status: "1".into(),
    };
    let refused = currency::save(&other, None, &input, None)
        .await
        .expect("save")
        .expect_err("refused");
    assert_eq!(refused[0].rule, CatalogRule::RootOnly);
    let (jpy, ..) = stored("JPY").await.expect("jpy");
    assert!(currency::delete(&other, &[jpy]).await.expect("delete").is_err());
    assert!(stored("EUR").await.is_none() && stored("JPY").await.is_some());
}

/// Changing the base needs the confirmation and a real rate; once confirmed, prices are converted and the new base
/// has rate 1.
#[laravel::test(app = create)]
async fn changing_the_base_needs_a_confirmation_and_keeps_every_price(app: Application) {
    shop().await;
    let owner = owner().await;
    db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, price, cost, status) VALUES ('P-B8C', 'P-B8C', 'p-b8c', 10, 6, 1)"
    )
    .insert()
    .await
    .expect("insert product");

    app.post(format!("{CURRENCIES}/rebase"))
        .acting_as(&owner)
        .json(json!({ "target": "VND", "old_base_rate": "0.00004", "confirmed": false }))
        .await
        .assert_invalid(&["confirmed"]);
    app.post(format!("{CURRENCIES}/rebase"))
        .acting_as(&owner)
        .json(json!({ "target": "USD", "old_base_rate": "1", "confirmed": true }))
        .await
        .assert_invalid(&["target", "old_base_rate"]);
    assert_eq!(
        stored("USD").await.map(|row| row.3),
        Some(1),
        "a refused change leaves the base"
    );

    app.post(format!("{CURRENCIES}/rebase"))
        .acting_as(&owner)
        .json(json!({ "target": "VND", "old_base_rate": "0.00005", "confirmed": true }))
        .await
        .assert_redirect_to(CURRENCIES);
    let (_, vnd_rate, _, vnd_base) = stored("VND").await.expect("vnd");
    let (_, usd_rate, _, usd_base) = stored("USD").await.expect("usd");
    assert_eq!((vnd_rate, vnd_base), (d("1"), 1));
    assert_eq!((usd_rate, usd_base), (d("0.00005"), 0));
    let price: Option<Decimal> = db::query!("SELECT price FROM gp247_shop_product WHERE id = 'P-B8C'")
        .scalar()
        .await
        .expect("price");
    assert_eq!(price, Some(d("200000")), "10 dollars at 20 000 dong");
}
