//! Feature-Test: many shoppers press the button in the same moment. These run on a database of their own with real
//! commits on many connections: what is checked is how requests compete for a row (NFR-PERF-checkout-concurrency).
// @aidlc-unit storefront
// @aidlc-story US-LW-checkout-idempotency
// @aidlc-story US-LW-006
// @aidlc-story US-api-commerce-place-order
// @aidlc-story US-api-admin-write-stock-batch
// @aidlc-adr ADR-storefront-place-order-web

mod support;

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use gp247_core::testing::{ConcurrentDatabase, guarded_concurrent_application};
use gp247_shop::payment_request::application::records::find_request;
use gp247_shop::payment_request::application::service::cancel;
use gp247_shop::shop_admin::application::customer::delete;
use gp247_shop::storefront::application::cart_store;
use gp247_shop::storefront::application::unpaid::cancel_overdue;
use gp247_shop::storefront::domain::cart::{Cart, CartLine};
use laravel::db::{self, col};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use support::buyer::{Buyer, open_ordering};
use support::checkout::{
    Browser, CASH, CheckoutProviders, GATEWAY, ONLINE, REFUSES, checkout_ready, d, gateway_paid, goes_to, order,
    requests, stock,
};
use support::customer::customer;
use support::erp::Erp;
use support::storefront::{ROOT, product_with};

/// The checkout application on the database for competing requests.
fn create() -> Application {
    let builder = support::customer::with_customers(support::storefront::builder()).with_providers(|providers| {
        providers.add(CheckoutProviders);
    });
    guarded_concurrent_application(builder, env!("CARGO_MANIFEST_DIR")).create()
}

/// A name no other run uses.
fn unique(name: &str) -> String {
    format!("{name}-{}", laravel::str::ulid().to_string().to_lowercase())
}

/// Orders containing product `id`.
async fn orders_with(id: &str) -> Vec<String> {
    db::query!("SELECT DISTINCT order_id FROM gp247_shop_order_detail WHERE product_id = {id} ORDER BY order_id")
        .select_as()
        .await
        .expect("orders")
}

/// Removes what this run made: its products, their orders and what hangs on them, and nothing else.
async fn remove(products: &[&str]) {
    gp247_core::testing::assert_test_database().await;
    for &product in products {
        for order in orders_with(product).await {
            for (id, _, _) in requests(&order).await {
                db::table("gp247_payment_movement")
                    .filter(col("request_id").eq(id))
                    .delete()
                    .await
                    .expect("remove the money of the run");
            }
            db::table("gp247_payment_request")
                .filter(col("subject_id").eq(order.clone()))
                .delete()
                .await
                .expect("remove the requests of the run");
            for (table, column) in [
                ("gp247_shop_order_history", "order_id"),
                ("gp247_shop_order_total", "order_id"),
                ("gp247_shop_order_effect", "order_id"),
                ("gp247_shop_order_detail", "order_id"),
                ("gp247_shop_order", "id"),
            ] {
                db::table(table)
                    .filter(col(column).eq(order.clone()))
                    .delete()
                    .await
                    .expect("remove an order of the run");
            }
        }
        db::query!("DELETE FROM gp247_shop_product_description WHERE product_id = {product}")
            .update()
            .await
            .expect("remove the texts of the run");
        db::query!("DELETE FROM gp247_shop_product WHERE id = {product}")
            .update()
            .await
            .expect("remove the product of the run");
    }
}

/// Everybody presses the button at once; returns where each was sent.
async fn press_together(shoppers: Vec<(Browser, support::checkout::Confirmed)>) -> Vec<String> {
    let presses: Vec<_> = shoppers
        .into_iter()
        .map(|(mut browser, confirmed)| laravel::task::spawn(async move { goes_to(&browser.place(&confirmed).await) }))
        .collect();
    let mut answers = Vec::new();
    for press in presses {
        answers.push(press.await.expect("the request ran"));
    }
    answers
}

/// Forty shoppers want the last ten: ten orders, nothing left, nobody else served and nobody charged for air.
#[laravel::test(app = create)]
async fn forty_shoppers_get_the_last_ten_and_not_one_more(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 10).await;
    let mut shoppers = Vec::new();
    for _ in 0..40 {
        let mut browser = Browser::new(&app);
        browser.add(&mug, "1").await;
        let confirmed = browser.confirm(CASH).await;
        shoppers.push((browser, confirmed));
    }
    let answers = press_together(shoppers).await;
    let (left, orders) = (stock(&mug).await, orders_with(&mug).await);
    remove(&[&mug]).await;
    assert_eq!(left, (d("0"), d("10")));
    assert_eq!(orders.len(), 10);
    let served: BTreeSet<&String> = answers.iter().filter(|to| to.starts_with("/order-success")).collect();
    assert_eq!(served.len(), 10, "{answers:?}");
    assert_eq!(answers.iter().filter(|to| *to == "/cart").count(), 30, "{answers:?}");
}

/// Ten presses of the same checkout make one order, and every press leads to it.
#[laravel::test(app = create)]
async fn ten_presses_of_one_checkout_make_one_order(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 10).await;
    let mut browser = Browser::new(&app);
    browser.add(&mug, "1").await;
    let confirmed = browser.confirm(CASH).await;
    let shoppers = (0..10).map(|_| (browser.clone(), confirmed.clone())).collect();
    let answers = press_together(shoppers).await;
    let (left, orders) = (stock(&mug).await, orders_with(&mug).await);
    remove(&[&mug]).await;
    assert_eq!((orders.len(), left), (1, (d("9"), d("1"))));
    let expected = format!("/order-success?order={}", orders[0]);
    assert!(answers.iter().all(|to| *to == expected), "{answers:?}");
}

/// A guest of an application with one mug in the cart who answered every step.
async fn application_with(app: &Application, mug: &str) -> Buyer {
    open_ordering().await;
    let mut guest = Buyer::new(app);
    guest.add(mug, 1).await;
    guest.ready(CASH).await;
    guest
}

/// The application of `guest` asks for the order with each of `keys` at once; `(status, code, order)` of every answer.
async fn ask_together(guest: &Buyer, keys: &[&str]) -> Vec<(u16, String, String)> {
    let asked: Vec<_> = keys
        .iter()
        .map(|key| {
            let (guest, key) = (guest.clone(), (*key).to_owned());
            laravel::task::spawn(async move {
                let answer = guest.place_with(&key, serde_json::json!({})).await;
                let body: serde_json::Value = serde_json::from_str(&answer.text()).expect("json");
                let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
                (
                    answer.status().as_u16(),
                    text(&body["code"]),
                    text(&body["data"]["order"]["id"]),
                )
            })
        })
        .collect();
    let mut answers = Vec::new();
    for answer in asked {
        answers.push(answer.await.expect("the request ran"));
    }
    answers
}

/// Removes the cart of `guest`.
async fn remove_cart(guest: &Buyer) {
    let token = guest.cart.as_deref().expect("a cart token");
    let owner = gp247_shop::api_commerce::application::owner::CartOwner::guest(token).expect("a guest");
    db::table("gp247_shop_shoppingcart")
        .filter(col("identifier").eq(owner.identifier()))
        .delete()
        .await
        .expect("remove the cart of the run");
}

/// An application that lost the answer and asks again while the first request still runs gets the order of the first one, never
/// "the cart is empty".
#[laravel::test(app = create)]
async fn one_key_sent_many_times_at_once_gives_one_order_to_all(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 10).await;
    let guest = application_with(&app, &mug).await;
    let answers = ask_together(&guest, &["one-wish-0001"; 8]).await;
    let (left, orders) = (stock(&mug).await, orders_with(&mug).await);
    remove(&[&mug]).await;
    remove_cart(&guest).await;
    assert_eq!((orders.len(), left), (1, (d("9"), d("1"))));
    assert!(
        answers
            .iter()
            .all(|(status, _, id)| matches!(status, 200 | 201) && *id == orders[0]),
        "{answers:?}"
    );
    assert_eq!(answers.iter().filter(|(status, ..)| *status == 201).count(), 1);
}

/// Taps that made a key each order the cart once.
#[laravel::test(app = create)]
async fn many_keys_at_once_order_one_cart_once(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 10).await;
    let guest = application_with(&app, &mug).await;
    let keys = [
        "tap-00001",
        "tap-00002",
        "tap-00003",
        "tap-00004",
        "tap-00005",
        "tap-00006",
    ];
    let answers = ask_together(&guest, &keys).await;
    let (left, orders) = (stock(&mug).await, orders_with(&mug).await);
    remove(&[&mug]).await;
    remove_cart(&guest).await;
    assert_eq!((orders.len(), left), (1, (d("9"), d("1"))));
    assert_eq!(
        answers.iter().filter(|(status, ..)| *status == 201).count(),
        1,
        "{answers:?}"
    );
    assert!(
        answers
            .iter()
            .all(|(status, code, _)| *status == 201 || code == "cart_empty" || code == "cart_conflict"),
        "{answers:?}"
    );
}

/// Orders of the same two products put in the cart in opposite order do not block each other.
#[laravel::test(app = create)]
async fn carts_filled_in_opposite_order_do_not_block_each_other(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 100).await;
    let hat = product_with(ROOT, &unique("hat"), "Hat", "9", "", 100).await;
    let mut shoppers = Vec::new();
    for turn in 0..20 {
        let mut browser = Browser::new(&app);
        let (first, second) = if turn % 2 == 0 { (&mug, &hat) } else { (&hat, &mug) };
        browser.add(first, "1").await;
        browser.add(second, "1").await;
        let confirmed = browser.confirm(CASH).await;
        shoppers.push((browser, confirmed));
    }
    let answers = press_together(shoppers).await;
    let left = (stock(&mug).await.0, stock(&hat).await.0);
    remove(&[&mug, &hat]).await;
    assert!(answers.iter().all(|to| to.starts_with("/order-success")), "{answers:?}");
    assert_eq!(left, (d("80"), d("80")));
}

/// A customer deleted by the shop in the moment they order: either the order is there and so are they, or neither is.
#[laravel::test(app = create)]
async fn a_customer_deleted_while_ordering_leaves_no_order_of_nobody(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 100).await;
    let mut customers = Vec::new();
    let mut races = Vec::new();
    for _ in 0..8 {
        let email = format!("{}@example.com", unique("ana"));
        let id = customer(&email).await;
        let mut browser = Browser::of(&app, &email).await;
        browser.add(&mug, "1").await;
        let confirmed = browser.confirm(CASH).await;
        customers.push(id.clone());
        races.push((browser, confirmed, id));
    }
    let mut tasks = Vec::new();
    for (mut browser, confirmed, id) in races {
        tasks.push(laravel::task::spawn(async move {
            browser.place(&confirmed).await;
        }));
        tasks.push(laravel::task::spawn(async move {
            delete(&[id], &None).await.expect("database").ok();
        }));
    }
    for task in tasks {
        task.await.expect("the race ran");
    }
    let mut orphans = Vec::new();
    let mut ordered = 0;
    for id in &customers {
        let orders = db::query!("SELECT COUNT(*) FROM gp247_shop_order WHERE customer_id = {id}")
            .scalar::<i64>()
            .await
            .expect("orders")
            .unwrap_or_default();
        let there = db::query!("SELECT COUNT(*) FROM gp247_shop_customer WHERE id = {id}")
            .scalar::<i64>()
            .await
            .expect("customer")
            .unwrap_or_default();
        ordered += orders;
        if (orders > 0) != (there > 0) {
            orphans.push((id.clone(), orders, there));
        }
    }
    let (left, orders) = (stock(&mug).await.0, orders_with(&mug).await.len());
    remove(&[&mug]).await;
    for id in customers {
        delete(&[id], &None).await.expect("database").expect("no order is left");
    }
    assert!(orphans.is_empty(), "{orphans:?}");
    assert_eq!(
        left,
        d("100") - laravel::numeric::Decimal::from(i64::try_from(orders).unwrap_or_default())
    );
    assert!(ordered <= 8);
}

/// A cart saved from one browser waits while the same customer signs in on another, so the sign-in's join and the
/// saved change never overwrite each other.
#[laravel::test(app = create)]
async fn saving_a_cart_waits_for_a_sign_in_of_the_same_customer(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let email = format!("{}@example.com", unique("ana"));
    let id = customer(&email).await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 10).await;
    let signing_in = {
        let id = id.clone();
        laravel::task::spawn(async move {
            db::transaction(async |_| {
                db::query!("SELECT pg_advisory_xact_lock(hashtextextended('gp247-cart:' || {id}::text, 0))")
                    .select()
                    .await?;
                laravel::task::sleep(600.milliseconds()).await;
                Ok(())
            })
            .await
            .expect("the sign-in");
        })
    };
    laravel::task::sleep(200.milliseconds()).await;
    let mut after = Cart::default();
    after
        .add(CartLine {
            product_id: mug.clone(),
            options: Default::default(),
            qty: d("1"),
            store_id: ROOT.to_string(),
        })
        .expect("a line");
    let started = std::time::Instant::now();
    cart_store::mirror(&id, &Cart::default(), &after).await.expect("saved");
    let waited = started.elapsed();
    signing_in.await.expect("the sign-in ran");
    remove(&[&mug]).await;
    delete(&[id], &None).await.expect("database").expect("no order is left");
    assert!(
        waited >= std::time::Duration::from_millis(250),
        "saved after {waited:?}"
    );
}

/// A sign-in pressed twice at once joins the guest's cart once: the second waits for the first and sees it was done.
#[laravel::test(app = create)]
async fn a_sign_in_pressed_twice_joins_the_guest_cart_once(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let email = format!("{}@example.com", unique("ana"));
    let id = customer(&email).await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 10).await;
    let mut guest = Cart::default();
    guest
        .add(CartLine {
            product_id: mug.clone(),
            options: Default::default(),
            qty: d("2"),
            store_id: ROOT.to_string(),
        })
        .expect("a line");
    let browser = unique("browser");
    let presses: Vec<_> = (0..2)
        .map(|_| {
            let (guest, browser, id) = (guest.clone(), browser.clone(), id.clone());
            laravel::task::spawn(async move { cart_store::join(&guest, &browser, &id).await.expect("joined") })
        })
        .collect();
    let mut counts = Vec::new();
    for press in presses {
        counts.push(press.await.expect("a press").cart.count());
    }
    remove(&[&mug]).await;
    delete(&[id], &None).await.expect("database").expect("no order is left");
    assert_eq!(counts.iter().max(), Some(&d("2")), "{counts:?}");
}

/// Two presses of "pay now" at once, with no open request left, ask for the money once.
#[laravel::test(app = create)]
async fn paying_twice_at_once_asks_for_the_money_once(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 10).await;
    GATEWAY.store(REFUSES, Ordering::SeqCst);
    let mut browser = Browser::new(&app);
    browser.add(&mug, "1").await;
    let placed = browser.buy(ONLINE).await.id;
    let id = placed.as_str();
    db::query!("UPDATE gp247_payment_request SET status = 'cancelled' WHERE subject_id = {id}")
        .update()
        .await
        .expect("the request was closed");
    let presses: Vec<_> = (0..8)
        .map(|_| {
            let (mut browser, id) = (browser.clone(), placed.clone());
            laravel::task::spawn(async move {
                browser.post("/order-pay", &[("order", &id)]).await;
            })
        })
        .collect();
    for press in presses {
        press.await.expect("the request ran");
    }
    let asked = requests(&placed).await;
    remove(&[&mug]).await;
    assert_eq!(
        asked.iter().filter(|request| request.1 == "open").count(),
        1,
        "{asked:?}"
    );
    assert_eq!(asked.len(), 2, "{asked:?}");
}

/// The money comes in the moment the order is being canceled: the order is paid, or canceled with the money recorded;
/// nothing hangs and nothing is lost.
#[laravel::test(app = create)]
async fn money_arriving_during_the_cancellation_is_never_lost(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 100).await;
    GATEWAY.store(REFUSES, Ordering::SeqCst);
    let mut placed = Vec::new();
    for _ in 0..8 {
        let mut browser = Browser::new(&app);
        browser.add(&mug, "1").await;
        let id = browser.buy(ONLINE).await.id;
        let order_id = id.as_str();
        db::query!(
            "UPDATE gp247_payment_request SET created_at = created_at - interval '2 days' WHERE subject_id = {order_id}"
        )
        .update()
        .await
        .expect("age");
        placed.push((requests(&id).await[0].0, id));
    }
    let mut tasks = vec![laravel::task::spawn(async {
        assert_eq!(cancel_overdue().await.expect("the run").failed, 0);
    })];
    for (request, _) in &placed {
        let request = *request;
        tasks.push(laravel::task::spawn(async move { gateway_paid(request, "8").await }));
    }
    for task in tasks {
        task.await.expect("the race ran");
    }
    let mut seen = Vec::new();
    for (_, id) in &placed {
        let now = order(id).await;
        seen.push((now.status, now.received));
    }
    let left = stock(&mug).await.0;
    remove(&[&mug]).await;
    assert!(seen.iter().all(|order| order.1 == d("8")), "{seen:?}");
    assert!(seen.iter().all(|order| order.0 == 2 || order.0 == 4), "{seen:?}");
    let kept = i64::try_from(seen.iter().filter(|order| order.0 == 2).count()).unwrap_or_default();
    assert_eq!(left, d("100") - laravel::numeric::Decimal::from(kept), "{seen:?}");
}

/// Closing a request while its money is being recorded waits for the record and leaves the request settled.
#[laravel::test(app = create)]
async fn closing_a_request_never_hides_money_just_recorded(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 10).await;
    GATEWAY.store(REFUSES, Ordering::SeqCst);
    let mut browser = Browser::new(&app);
    browser.add(&mug, "1").await;
    let placed = browser.buy(ONLINE).await.id;
    let request = requests(&placed).await[0].0;
    let row = find_request(request, None).await.expect("database").expect("request");
    let webhook = laravel::task::spawn(async move {
        db::transaction(async |_| {
            gateway_paid(request, "8").await;
            laravel::task::sleep(600.milliseconds()).await;
            Ok(())
        })
        .await
        .expect("the money is recorded");
    });
    laravel::task::sleep(250.milliseconds()).await;
    let closed = cancel(&row, None).await.expect("database");
    webhook.await.expect("the webhook ran");
    let status = requests(&placed).await[0].1.clone();
    remove(&[&mug]).await;
    assert!(closed.is_err(), "it holds money");
    assert_eq!(status, "settled");
}

/// Load check of NFR-PERF-checkout-concurrency, run by hand on the concurrent test database (release build):
/// `cargo nextest run --release -p gp247-shop --test storefront_checkout_concurrency --run-ignored only --no-capture`.
/// Two hundred shoppers arrive spread evenly over one second, and each presses "place order" twice at the same
/// moment, on a product with 150 left: every shopper gets at most one order, stock never goes below zero, and the
/// P95 of a press stays within 500 ms.
///
/// WHY a hand-built runtime: `#[laravel::test]` runs on one thread, so 400 in-process requests would queue on one
/// core and time the test harness, not the server. This builds a multi-threaded runtime like `serve` and then does
/// what the macro does (create the application, run inside its scope).
#[test]
#[ignore = "benchmark: run by hand (see the doc comment)"]
fn two_hundred_shoppers_pressing_twice_keep_stock_and_orders_right() {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("the benchmark runtime")
        .block_on(async {
            let application = create();
            application
                .scope(async || two_hundred_shoppers(application.clone()).await)
                .await;
        });
}

/// The body of the load check above.
async fn two_hundred_shoppers(app: Application) {
    const SHOPPERS: usize = 200;
    const STOCK: i32 = 150;
    // WHY spread: "200 concurrent checkouts" of the NFR means shoppers arriving within one second, not 400 requests
    // in the same tick; the two presses of one shopper still race each other.
    const ARRIVALS_MS: usize = 1_000;
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", STOCK).await;
    let mut shoppers = Vec::new();
    for _ in 0..SHOPPERS {
        let mut browser = Browser::new(&app);
        browser.add(&mug, "1").await;
        let confirmed = browser.confirm(CASH).await;
        shoppers.push((browser, confirmed));
    }
    let started = std::time::Instant::now();
    let presses: Vec<_> = shoppers
        .into_iter()
        .enumerate()
        .flat_map(|(shopper, (browser, confirmed))| {
            let arrives = i64::try_from(shopper * ARRIVALS_MS / SHOPPERS).unwrap_or(0);
            [browser.clone(), browser].map(|mut browser| {
                let confirmed = confirmed.clone();
                laravel::task::spawn(async move {
                    laravel::task::sleep(arrives.milliseconds()).await;
                    let pressed = std::time::Instant::now();
                    let to = goes_to(&browser.place(&confirmed).await);
                    (shopper, to, pressed.elapsed())
                })
            })
        })
        .collect();
    let mut answers = Vec::new();
    for press in presses {
        answers.push(press.await.expect("the request ran"));
    }
    let wall = started.elapsed();
    let (left, orders) = (stock(&mug).await, orders_with(&mug).await);
    remove(&[&mug]).await;
    let mut times: Vec<_> = answers.iter().map(|(_, _, took)| *took).collect();
    times.sort();
    let p95 = times[(times.len() * 95).div_ceil(100) - 1];
    let mut served = std::collections::BTreeMap::<usize, BTreeSet<&String>>::new();
    for (shopper, to, _) in &answers {
        if to.starts_with("/order-success") {
            served.entry(*shopper).or_default().insert(to);
        }
    }
    println!(
        "{SHOPPERS} shoppers x 2 presses: {} orders, stock left {}, sold {}, P50 {:?}, P95 {p95:?}, max {:?}, wall {wall:?}",
        orders.len(),
        left.0,
        left.1,
        times[times.len() / 2],
        times[times.len() - 1],
    );
    assert_eq!(left, (d("0"), d("150")), "no more sold than the stock");
    assert_eq!(orders.len(), 150, "one order per unit of stock");
    assert_eq!(served.len(), 150, "150 shoppers served");
    assert!(
        served.values().all(|to| to.len() == 1),
        "both presses of a shopper lead to one order"
    );
    assert!(
        p95 <= std::time::Duration::from_millis(500),
        "P95 of a press {p95:?} is above 500 ms"
    );
}

/// Many warehouse tools and shoppers move the stock of the same products in the same moment: every receipt counts once, every sale
/// counts, and nobody waits for the other for ever.
#[laravel::test(app = create)]
async fn receipts_and_orders_of_one_moment_all_count(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    checkout_ready().await;
    let mug = product_with(ROOT, &unique("mug"), "Mug", "5", "", 100).await;
    let hat = product_with(ROOT, &unique("hat"), "Hat", "9", "", 100).await;
    let name = unique("erp");
    support::admin::admin(&name, Some("administrator")).await;
    let erp = Erp::of(&app, &name).await;
    let mut shoppers = Vec::new();
    for _ in 0..10 {
        let mut browser = Browser::new(&app);
        browser.add(&mug, "1").await;
        browser.add(&hat, "1").await;
        let confirmed = browser.confirm(CASH).await;
        shoppers.push((browser, confirmed));
    }
    let list = |turn: usize| {
        let (one, other) = if turn.is_multiple_of(2) {
            (&mug, &hat)
        } else {
            (&hat, &mug)
        };
        serde_json::json!({ "items": [{ "id": one, "delta": 3 }, { "id": other, "delta": 2 }] })
    };
    let run = laravel::str::ulid().to_string();
    let receipts: Vec<_> = (0..20)
        .map(|turn| {
            // Every receipt is sent twice, as a tool does that got no answer.
            let (erp, key, list) = (erp.clone(), format!("receipt-{run}-{}", turn / 2), list(turn / 2));
            laravel::task::spawn(async move {
                let answer = erp.send("POST", "/stock/batch", Some(&key), list).await;
                answer.status().as_u16()
            })
        })
        .collect();
    let answers = press_together(shoppers).await;
    let mut told = Vec::new();
    for receipt in receipts {
        told.push(receipt.await.expect("the request ran"));
    }
    let (mugs, hats) = (stock(&mug).await, stock(&hat).await);
    remove(&[&mug, &hat]).await;
    remove_account(&name).await;
    assert!(answers.iter().all(|to| to.starts_with("/order-success")), "{answers:?}");
    assert!(told.iter().all(|status| matches!(status, 200 | 409)), "{told:?}");
    // Ten receipts of 3 and 2 in turn, less ten sales of one.
    assert_eq!((mugs, hats), ((d("115"), d("10")), (d("115"), d("10"))));
}

/// Removes the account of a tool and the answers kept for it.
async fn remove_account(name: &str) {
    let id: String = db::query!("SELECT id FROM gp247_admin_user WHERE username = {name}")
        .scalar()
        .await
        .expect("read")
        .expect("the account");
    let scope = format!("admin:{id}");
    db::query!("DELETE FROM gp247_api_idempotency WHERE scope = {scope}")
        .delete()
        .await
        .expect("answers");
    for statement in [
        ("gp247_admin_role_user", "user_id"),
        ("gp247_api_session", "tokenable_id"),
        ("gp247_admin_user", "id"),
    ] {
        db::table(statement.0)
            .filter(col(statement.1).eq(id.clone()))
            .delete()
            .await
            .expect("the account of the run");
    }
}
