//! Feature-Test: the shop's figures on the first page of the admin area and on the report screen — orders by the day they
//! were placed without the canceled and failed ones, converted to the base currency; completed orders in their own
//! currency; and never a figure of a store the administrator does not work on, or of a list they may not open.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-006
// @aidlc-story US-SADM-revenue-semantics
// @aidlc-story US-SADM-dashboard-store-scope
// @aidlc-story US-AUI-005
// @aidlc-adr ADR-shop-admin-report-figures

mod support;

use gp247_core::admin_shell::application::dashboard_data::figures;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::kernel::StoreId;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use gp247_shop::compat_foundation::application::currency_rebase::rebase;
use gp247_shop::shop_admin::application::report;
use gp247_shop::shop_admin::domain::report::{first_day, first_month};
use gp247_shop::shop_admin::infrastructure::handlers::report::sales;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use support::admin::{ADMIN, admin, create};
use support::order::{ROOT, order, product, set_config, statuses};
use support::storefront::{VENDOR, shop_ready, vendor_store};

const KEYS: [&str; 7] = [
    "shop.total_orders",
    "shop.total_products",
    "shop.total_customers",
    "shop.orders_by_day",
    "shop.value_by_month",
    "shop.newest_orders",
    "shop.newest_customers",
];

/// Orders of the root store and of another one, in each status and in two currencies.
async fn orders() {
    assert_test_database().await;
    shop_ready().await;
    vendor_store().await;
    statuses().await;
    product(ROOT, "TEE", "9").await;
    product(VENDOR, "CUP", "9").await;
    order(ROOT, "ORD-NEW", 1, &[("PRD-TEE", "1", "100")]).await;
    order(ROOT, "ORD-DONE", 5, &[("PRD-TEE", "1", "40")]).await;
    order(ROOT, "ORD-CANCELED", 4, &[("PRD-TEE", "1", "1000")]).await;
    order(ROOT, "ORD-FAILED", 6, &[("PRD-TEE", "1", "1000")]).await;
    order(ROOT, "ORD-DONG", 5, &[("PRD-TEE", "1", "250000")]).await;
    order(VENDOR, "ORD-VENDOR", 5, &[("PRD-CUP", "1", "7")]).await;
    db::query!("UPDATE gp247_shop_order SET currency = 'VND', exchange_rate = 25000 WHERE id = 'ORD-DONG'")
        .update()
        .await
        .expect("an order in dong");
}

/// The administrator of store `store` on a site with several.
fn scope(store: &str) -> AdminStore {
    AdminStore::of_many(StoreId::parse(store).expect("store"))
}

/// Every figure of the first page for `scope`.
async fn dashboard(scope: &AdminStore) -> Value {
    json!(figures(&KEYS.map(String::from), scope).await)
}

/// The last bar of a chart: today, or this month.
fn last(chart: &Value) -> (&str, &str) {
    let bar = chart.as_array().and_then(|bars| bars.last()).expect("a bar");
    (
        bar["value"].as_str().expect("value"),
        bar["text"].as_str().expect("text"),
    )
}

/// The charts count what was placed: not the canceled and failed orders, those in another currency converted.
#[laravel::test(app = create)]
async fn the_charts_show_the_value_of_the_orders_placed(_app: Application) {
    orders().await;
    let root = Some(StoreId::root());
    let months = report::value_by_month(&root).await.expect("months");
    assert_eq!(
        (months.len(), months.last().expect("now").text.as_str()),
        (13, "$150.00")
    );
    assert!(months[..12].iter().all(|month| month.text == "$0.00"));
    let days = report::orders_by_day(&root).await.expect("days");
    assert_eq!(days.last().expect("today").text, "3");
}

/// An order without a rate, or with rate 0, counts as one in the base currency instead of disappearing.
#[laravel::test(app = create)]
async fn an_order_without_a_rate_is_not_left_out(_app: Application) {
    orders().await;
    db::query!("UPDATE gp247_shop_order SET exchange_rate = NULL WHERE id = 'ORD-NEW'")
        .update()
        .await
        .expect("no rate");
    db::query!("UPDATE gp247_shop_order SET exchange_rate = 0 WHERE id = 'ORD-DONE'")
        .update()
        .await
        .expect("rate 0");
    let months = report::value_by_month(&Some(StoreId::root())).await.expect("months");
    assert_eq!(months.last().expect("now").text, "$150.00");
}

/// Notes that order `id` was placed now, by the clock of the application.
async fn placed_now(id: &str) {
    let now = laravel::now().timestamp();
    db::query!("UPDATE gp247_shop_order SET created_at = {now} WHERE id = {id}")
        .update()
        .await
        .expect("placed");
}

/// The sum of the bars.
async fn placed_in_all() -> Decimal {
    let months = report::value_by_month(&Some(StoreId::root())).await.expect("months");
    months
        .iter()
        .map(|month| month.value.parse::<Decimal>().expect("number"))
        .sum()
}

/// After a change of the base currency the orders before and after it are added up in the new one, and also after a second.
#[laravel::test(app = create)]
async fn a_change_of_the_base_currency_does_not_mix_two_currencies(app: Application) {
    orders().await;
    for id in ["ORD-NEW", "ORD-DONE", "ORD-DONG"] {
        placed_now(id).await;
    }
    app.travel(1.minute());
    rebase("VND", &"0.00004".parse().expect("rate"))
        .await
        .expect("dong is the base");
    app.travel(1.minute());
    // 50,000 dong, placed while the dong is the base.
    order(ROOT, "ORD-AFTER", 1, &[("PRD-TEE", "1", "50000")]).await;
    db::query!("UPDATE gp247_shop_order SET currency = 'VND' WHERE id = 'ORD-AFTER'")
        .update()
        .await
        .expect("in dong");
    placed_now("ORD-AFTER").await;
    assert_eq!(placed_in_all().await, Decimal::from(150 * 25_000 + 50_000));

    app.travel(1.minute());
    rebase("USD", &Decimal::from(25_000)).await.expect("and back");
    let sum = placed_in_all().await;
    assert_eq!(
        gp247_core::kernel::round_half_away(&sum, 2),
        Decimal::from(152),
        "{sum}"
    );
}

/// Completed orders stay in the currency they were placed in.
#[laravel::test(app = create)]
async fn completed_orders_are_summed_in_their_own_currency(_app: Application) {
    orders().await;
    let mut totals = report::completed_by_currency(&None).await.expect("totals");
    totals.sort_by(|a, b| a.currency.cmp(&b.currency));
    let shown: Vec<(&str, &str, i64)> = totals
        .iter()
        .map(|total| (total.currency.as_str(), total.total.as_str(), total.orders))
        .collect();
    assert_eq!(shown, [("USD", "$47.00", 2), ("VND", "250.000đ", 1)]);
}

/// The administrator of a store sees its figures only; the root administrator those of every store.
#[laravel::test(app = create)]
async fn a_store_never_sees_the_figures_of_another(_app: Application) {
    orders().await;
    for (id, store) in [("CUS-ROOT", ROOT), ("CUS-VENDOR", VENDOR)] {
        db::query!(
            "INSERT INTO gp247_shop_customer (id, first_name, email, status, store_id, created_at)
             VALUES ({id}, {id}, {id} || '@example.test', 1, {store}, LOCALTIMESTAMP(0))"
        )
        .insert()
        .await
        .expect("customer");
    }

    let vendor = dashboard(&scope(VENDOR)).await;
    assert_eq!(vendor["shop.total_orders"]["value"], 1);
    assert_eq!(vendor["shop.total_products"]["value"], 1);
    assert_eq!(vendor["shop.total_customers"]["value"], 1);
    assert_eq!(last(&vendor["shop.orders_by_day"]), ("1", "1"));
    assert_eq!(last(&vendor["shop.value_by_month"]).1, "$7.00");
    let text = vendor.to_string();
    assert!(text.contains("ORD-VENDOR") && text.contains("CUS-VENDOR"), "{text}");
    for other in ["ORD-NEW", "ORD-DONE", "ORD-DONG", "CUS-ROOT"] {
        assert!(!text.contains(other), "{other} in {text}");
    }

    let root = dashboard(&scope(ROOT)).await;
    assert_eq!(root["shop.total_orders"]["value"], 6);
    assert_eq!(root["shop.total_customers"]["value"], 2);
    assert_eq!(last(&root["shop.value_by_month"]).1, "$157.00");
}

/// The report screen has the figures of the store only, its totals too.
#[laravel::test(app = create)]
async fn the_report_shows_the_figures_of_the_store(app: Application) {
    orders().await;
    db::query!("UPDATE gp247_shop_product SET sold = 3 WHERE id = 'PRD-TEE'")
        .update()
        .await
        .expect("sold");
    let owner = admin("owner", Some("administrator")).await;
    let page = app
        .get(format!("{ADMIN}/report/product"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_crate_page(&page, "shop::report/Sales", env!("CARGO_MANIFEST_DIR"));
    page.equals("tiles.0.value", 6)
        .equals("tiles.1.value", 1)
        .equals("tiles.2.value", 2)
        .equals("bestSellers.0.sku", "TEE")
        .equals("bestSellers.0.name", "tee")
        .equals("bestSellers.0.sold", "3")
        .has_count("bestSellers", 1)
        .has_count("valueByMonth", 13);
}

/// The report of a store has nothing of another store in any of its parts.
#[laravel::test(app = create)]
async fn the_report_of_a_store_has_nothing_of_another(_app: Application) {
    orders().await;
    db::query!("UPDATE gp247_shop_product SET sold = CASE id WHEN 'PRD-CUP' THEN 1 ELSE 50 END")
        .update()
        .await
        .expect("sold");
    let figures = json!(sales(&scope(VENDOR)).await.expect("figures"));
    let tiles: Vec<&Value> = figures["tiles"]
        .as_array()
        .expect("tiles")
        .iter()
        .map(|tile| &tile["value"])
        .collect();
    assert_eq!(tiles, [&json!(1), &json!(0), &json!(1), &json!(0)]);
    assert_eq!(last(&figures["ordersByDay"]).0, "1");
    assert_eq!(last(&figures["valueByMonth"]).1, "$7.00");
    assert_eq!(
        figures["completed"],
        json!([{ "currency": "USD", "total": "$7.00", "orders": 1 }])
    );
    assert_eq!(figures["bestSellers"].as_array().expect("sellers").len(), 1);
    assert_eq!(figures["bestSellers"][0]["sku"], "CUP");
}

/// The charts begin at the first moment of their first day and month, and no sooner.
#[laravel::test(app = create)]
async fn the_charts_begin_with_their_first_day_and_month(_app: Application) {
    orders().await;
    let today = laravel::time::today();
    let (day, month) = (first_day(today), first_month(today));
    for (id, first) in [("ORD-NEW", day), ("ORD-DONE", month)] {
        let first = first.to_string();
        db::query!("UPDATE gp247_shop_order SET created_at = CAST({first} AS date) WHERE id = {id}")
            .update()
            .await
            .expect("the first moment");
    }
    for (id, first) in [("ORD-DONG", month), ("ORD-VENDOR", day)] {
        let first = first.to_string();
        db::query!(
            "UPDATE gp247_shop_order SET created_at = CAST({first} AS date) - interval '1 second' WHERE id = {id}"
        )
        .update()
        .await
        .expect("a second sooner");
    }
    let days = report::orders_by_day(&None).await.expect("days");
    assert_eq!(days[0].text, "1");
    assert_eq!(days[1..].iter().filter(|bar| bar.text != "0").count(), 0);
    let months = report::value_by_month(&None).await.expect("months");
    assert_eq!(months[0].text, "$40.00");
}

/// The addresses of customers stay on the server when the shop does not use them.
#[laravel::test(app = create)]
async fn hidden_addresses_are_not_sent(_app: Application) {
    orders().await;
    db::query!("UPDATE gp247_shop_order SET email = 'ann@example.test'")
        .update()
        .await
        .expect("addresses");
    set_config(ROOT, "customer_email", "1").await;
    assert!(dashboard(&scope(ROOT)).await.to_string().contains("ann@example.test"));
    set_config(ROOT, "customer_email", "0").await;
    assert!(!dashboard(&scope(ROOT)).await.to_string().contains("ann@example.test"));
}

/// Whoever may not open the orders gets neither their blocks nor their figures, and not the report.
#[laravel::test(app = create)]
async fn the_figures_are_for_those_who_may_open_the_lists(app: Application) {
    orders().await;
    let owner = admin("owner", Some("administrator")).await;
    let page = app.get(ADMIN).acting_as(&owner).await.assert_ok().assert_inertia();
    page.missing("widgetData");
    let loaded = page.load_deferred_props().await;
    let data = loaded.prop("widgetData").cloned().expect("figures");
    assert_eq!(data.as_object().expect("by widget").len(), KEYS.len());
    assert_eq!(data["shop.total_orders"]["value"], 6);

    let writer = admin("writer", None).await;
    db::query!("INSERT INTO gp247_admin_permission (name, slug, http_uri) VALUES ('Products', 'test.products', 'GET::gp247_admin,GET::gp247_admin/product')")
        .insert()
        .await
        .expect("permission");
    db::query!("INSERT INTO gp247_admin_user_permission (user_id, permission_id) SELECT 'AU-writer', id FROM gp247_admin_permission WHERE slug = 'test.products'")
        .insert()
        .await
        .expect("granted");
    gp247_core::rbac::application::manage::invalidate()
        .await
        .expect("read again");
    let page = app.get(ADMIN).acting_as(&writer).await.assert_ok().assert_inertia();
    let loaded = page.load_deferred_props().await;
    let data = loaded.prop("widgetData").cloned().expect("figures");
    let keys: Vec<&String> = data.as_object().expect("by widget").keys().collect();
    assert_eq!(keys, ["shop.total_products"]);
    app.get(format!("{ADMIN}/report/product"))
        .acting_as(&writer)
        .await
        .assert_forbidden();
}
