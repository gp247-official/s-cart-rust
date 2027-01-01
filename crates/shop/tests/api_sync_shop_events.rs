//! Feature-Test: what happens in the shop reaches the event log, wherever it was done, and says nothing of who the customer is.
// @aidlc-unit api-sync
// @aidlc-story US-api-admin-write-shop-events
// @aidlc-story US-api-sync-event-record

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::api_sync::application::events::EVENT_LOG;
use gp247_core::compat_foundation::application::api::switches::turn;
use gp247_core::kernel::StoreId;
use gp247_shop::compat_foundation::application::stock::{sale_settings, take_stock_of};
use gp247_shop::shipping::ShipmentStatus;
use gp247_shop::shop_admin::application::order::ledger::{Entry, Source, record_by_hand};
use gp247_shop::shop_admin::application::order::status::{change_shipping_status, change_status};
use gp247_shop::shop_admin::domain::order::ledger::EntryKind;
use gp247_shop::shop_admin::domain::order::status::CANCELED;
use gp247_shop::shop_shipping::application::events::{SOURCE_SYNC, apply_events};
use gp247_shop::shop_shipping::application::shipments;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::admin::owner;
use support::catalog::{category, form, id_of, with};
use support::checkout::{Browser, CASH, checkout_ready, d};
use support::order::{ROOT, admin_context, order, product, statuses};
use support::shipping::{CORE_SHIP, event as tracking_event, order as shipped_order, shipments_create, shipping_on};

const PRODUCTS: &str = "/gp247_admin/product";
const CUSTOMERS: &str = "/gp247_admin/customer";

/// Turns the log on.
async fn log_on() {
    assert!(turn(EVENT_LOG.key, true).await.expect("save the switch"));
}

/// The log, oldest first: `(kind, subject, data, source, actor)`.
async fn log() -> Vec<(String, String, Value, String, Option<String>)> {
    db::query!(
        "SELECT type, subject_id, data, source, actor_type || ':' || actor_id FROM gp247_api_event WHERE store_id = '1' ORDER BY id"
    )
    .select_as::<(String, String, String, String, Option<String>)>()
    .await
    .expect("read the log")
    .into_iter()
    .map(|(kind, subject, data, source, actor)| {
        (kind, subject, serde_json::from_str(&data).expect("json"), source, actor)
    })
    .collect()
}

/// Kinds and data of the log.
async fn told() -> Vec<(String, Value)> {
    log()
        .await
        .into_iter()
        .map(|(kind, _, data, ..)| (kind, data))
        .collect()
}

/// Empties the log.
async fn forget() {
    db::query!("DELETE FROM gp247_api_event")
        .delete()
        .await
        .expect("empty the log");
}

/// Posts `form` to `path` as `admin`, who gets it saved.
async fn save(app: &Application, admin: &AdminUser, path: &str, form: Value) {
    app.post(path).acting_as(admin).json(form).await.assert_redirect();
}

/// An order of a shopper: the order with its total, and the stock it took. Nothing says who bought.
#[laravel::test(app = support::checkout::create)]
async fn an_order_of_a_shopper_is_told_with_its_stock(app: Application) {
    checkout_ready().await;
    log_on().await;
    let mug = support::storefront::product(ROOT, "mug", "Mug", "5").await;
    let left = support::checkout::stock(&mug).await.0 - d("2");
    let mut guest = Browser::new(&app);
    guest.add(&mug, "2").await;
    let placed = guest.buy(CASH).await;
    let log = log().await;
    let of = |kind: &str| {
        log.iter()
            .find(|event| event.0 == kind)
            .unwrap_or_else(|| panic!("no {kind}: {log:?}"))
    };
    let (_, subject, data, source, _) = of("order.created");
    assert_eq!((subject, source.as_str()), (&placed.id, "web"));
    assert_eq!((&data["status"], &data["currency"]), (&json!(1), &json!("USD")));
    assert!(data["total"].as_f64().expect("a number") >= 10.0);
    let (_, subject, data, ..) = of("stock.changed");
    assert_eq!(subject, &mug);
    assert_eq!(
        data,
        &json!({ "delta": -2, "stock": left.to_string().parse::<f64>().map(|n| n as i64).expect("whole") })
    );
    assert_eq!(
        log.iter().filter(|event| event.0.starts_with("order.created")).count(),
        1
    );
}

/// While the log is off nothing is kept.
#[laravel::test(app = support::create)]
async fn nothing_is_kept_while_the_log_is_off(_app: Application) {
    statuses().await;
    let shirt = product(ROOT, "OFF", "5").await;
    order(ROOT, "O-1", 1, &[(&shirt, "1", "10")]).await;
    change_status(&admin_context(ROOT), "O-1", CANCELED, None)
        .await
        .expect("database")
        .expect("changed");
    assert_eq!(told().await, []);
}

/// Cancelling an order tells its new status and the stock that came back.
#[laravel::test(app = support::create)]
async fn a_cancelled_order_gives_its_stock_back(_app: Application) {
    statuses().await;
    log_on().await;
    let shirt = product(ROOT, "SHIRT", "5").await;
    order(ROOT, "O-1", 1, &[(&shirt, "2", "10")]).await;
    let context = admin_context(ROOT);
    change_shipping_status(&context, "O-1", 2)
        .await
        .expect("database")
        .expect("known status");
    change_status(&context, "O-1", CANCELED, None)
        .await
        .expect("database")
        .expect("changed");
    let mut told = told().await;
    told.sort_by(|a, b| (&a.0, a.1.to_string()).cmp(&(&b.0, b.1.to_string())));
    assert_eq!(
        told,
        [
            (
                "order.status_changed".into(),
                json!({ "field": "shipping_status", "from": 1, "to": 2 })
            ),
            (
                "order.status_changed".into(),
                json!({ "field": "status", "from": 1, "to": CANCELED })
            ),
            ("stock.changed".into(), json!({ "delta": 2, "stock": 7 })),
        ]
    );
}

/// Money received tells the new payment status with what was received and is still owed.
#[laravel::test(app = support::create)]
async fn a_payment_is_told_with_what_is_owed(_app: Application) {
    statuses().await;
    log_on().await;
    let shirt = product(ROOT, "SHIRT", "5").await;
    order(ROOT, "O-1", 1, &[(&shirt, "2", "10.50")]).await;
    let entry = Entry {
        kind: EntryKind::Payment,
        amount: d("21"),
        method: None,
        reference: None,
        paid_at: None,
        note: None,
        source: Source::Manual,
        history: None,
    };
    record_by_hand(&admin_context(ROOT), "O-1", entry)
        .await
        .expect("database")
        .expect("recorded");
    let told = told().await;
    let (_, data) = told
        .iter()
        .find(|(kind, _)| kind == "order.payment_status_changed")
        .unwrap_or_else(|| panic!("{told:?}"));
    assert_eq!(
        (&data["from"], &data["received"], &data["balance"]),
        (&json!(1), &json!(21), &json!(0))
    );
}

/// A carrier that moves an order on is told like an administrator who does.
#[laravel::test(app = shipments_create)]
async fn a_carrier_moves_the_shipping_status(_app: Application) {
    shipping_on().await;
    shipped_order("ORD-1", "CashPayment", "300000", 1).await;
    let facts = shipments::order("ORD-1", None).await.expect("order").expect("exists");
    let input = shipments::defaults(&facts, "vi").await.expect("defaults");
    let shipment = shipments::create(&facts, &input, "ADM1", "vi").await.expect("booked");
    log_on().await;
    let now = laravel::now().timestamp().as_second();
    let delivered = tracking_event(&shipment.tracking_number, Some(ShipmentStatus::Delivered), "done", now);
    apply_events(CORE_SHIP, vec![delivered], SOURCE_SYNC, "vi")
        .await
        .expect("apply");
    let told = told().await;
    let moved = told.iter().find(|(kind, _)| kind == "order.status_changed");
    let (_, data) = moved.unwrap_or_else(|| panic!("{told:?}"));
    assert_eq!(data["field"], "shipping_status");
    assert_ne!(data["from"], data["to"]);
}

/// An order that cannot take its stock takes none and tells nothing.
#[laravel::test(app = support::create)]
async fn a_sale_refused_for_want_of_stock_tells_nothing(_app: Application) {
    log_on().await;
    for (key, value) in [("product_stock", "1"), ("product_buy_out_of_stock", "0")] {
        support::order::set_config("0", key, value).await;
    }
    let (plenty, few) = (product(ROOT, "A-MANY", "9").await, product(ROOT, "B-FEW", "1").await);
    let lines = [(plenty, Decimal::from(2)), (few, Decimal::from(2))];
    let settings = sale_settings(&StoreId::root()).await.expect("settings");
    assert!(take_stock_of(&lines, &settings).await.expect("database").is_err());
    assert_eq!(told().await, []);
}

/// A movement that is undone with the work it was part of tells nothing, one that stands alone is told.
#[laravel::test(app = support::create)]
async fn a_movement_that_is_undone_tells_nothing(_app: Application) {
    log_on().await;
    let shirt = product(ROOT, "SHIRT", "5").await;
    let settings = sale_settings(&StoreId::root()).await.expect("settings");
    let line = [(shirt.clone(), Decimal::from(2))];
    let undone: laravel::Result<()> = db::transaction(async |_| {
        assert!(take_stock_of(&line, &settings).await?.is_ok());
        Err(laravel::Error::msg("the order failed"))
    })
    .await;
    assert!(undone.is_err());
    assert_eq!(told().await, []);
    assert!(take_stock_of(&line, &settings).await.expect("database").is_ok());
    assert_eq!(
        told().await,
        [("stock.changed".into(), json!({ "delta": -2, "stock": 3 }))]
    );
}

/// A search index that cannot be told keeps neither the save nor the log from what they do.
#[laravel::test(app = support::admin::create)]
async fn a_broken_search_index_hides_no_change(app: Application) {
    gp247_core::testing::assert_test_database().await;
    log_on().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    save(&app, &owner, PRODUCTS, form("STK", &shirts)).await;
    let id = id_of("STK").await.expect("created");
    db::query!("ALTER TABLE gp247_shop_search_doc RENAME TO search_gone")
        .update()
        .await
        .expect("break the index");
    let priced = with(form("STK", &shirts), json!({ "price": "120" }));
    save(&app, &owner, &format!("{PRODUCTS}/edit/{id}"), priced).await;
    assert_eq!(
        told().await,
        [("product.updated".into(), json!({ "fields": ["price"], "status": 1 }))]
    );
}

/// An administrator's change names the columns that changed; saving the form as it was tells nothing.
#[laravel::test(app = support::admin::create)]
async fn a_product_tells_which_fields_changed(app: Application) {
    gp247_core::testing::assert_test_database().await;
    log_on().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    save(&app, &owner, PRODUCTS, form("STK", &shirts)).await;
    assert_eq!(told().await, [], "a new product is found by its time of change");
    let id = id_of("STK").await.expect("created");
    let edit = format!("{PRODUCTS}/edit/{id}");
    save(&app, &owner, &edit, form("STK", &shirts)).await;
    assert_eq!(told().await, [], "nothing changed");

    save(
        &app,
        &owner,
        &edit,
        with(form("STK", &shirts), json!({ "price": "120", "stock": "3" })),
    )
    .await;
    let log = log().await;
    let changed: Vec<(&str, &Value)> = log.iter().map(|event| (event.0.as_str(), &event.2)).collect();
    assert!(
        changed.contains(&("product.updated", &json!({ "fields": ["price"], "status": 1 }))),
        "{changed:?}"
    );
    assert!(
        changed.contains(&("stock.changed", &json!({ "delta": -7, "stock": 3 }))),
        "{changed:?}"
    );
    assert!(
        log.iter()
            .all(|event| event.1 == id && event.3 == "admin" && event.4.as_deref() == Some("admin:AU-owner"))
    );

    forget().await;
    let mut reworded = with(form("STK", &shirts), json!({ "price": "120", "stock": "3" }));
    reworded["descriptions"]["en"]["keyword"] = json!("cotton");
    save(&app, &owner, &edit, reworded).await;
    assert_eq!(
        told().await,
        [(
            "product.updated".into(),
            json!({ "fields": ["descriptions"], "status": 1 })
        )]
    );

    forget().await;
    save(&app, &owner, &format!("{PRODUCTS}/delete"), json!({ "ids": [id] })).await;
    assert_eq!(told().await, [("product.deleted".into(), json!({ "sku": "STK" }))]);
}

/// A customer's change names the fields and never what is in them.
#[laravel::test(app = support::admin::create)]
async fn a_customer_is_told_without_who_they_are(app: Application) {
    gp247_core::testing::assert_test_database().await;
    log_on().await;
    let owner = owner().await;
    let thu = json!({ "first_name": "Thu", "status": "1", "address": { "address1": "3 Tran Phu" } });
    save(&app, &owner, CUSTOMERS, thu.clone()).await;
    assert_eq!(told().await, [("customer.created".into(), json!({ "status": 1 }))]);
    let id = log().await.remove(0).1;
    forget().await;
    let edit = format!("{CUSTOMERS}/edit/{id}");
    save(&app, &owner, &edit, with(thu, json!({ "first_name": "Thuy" }))).await;
    assert_eq!(
        told().await,
        [(
            "customer.updated".into(),
            json!({ "fields": ["first_name"], "status": 1 })
        )]
    );
}
