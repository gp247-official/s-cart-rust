//! Feature-Test: an application orders once per key, for the price it showed, pays at the gateway, reads what became of the order and
//! calls it off while nothing was paid — and the order is the one the site would have made.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-place-order
// @aidlc-story US-api-commerce-hosted-payment
// @aidlc-story US-api-commerce-payment-status
// @aidlc-story US-api-commerce-cancel-unpaid-order
// @aidlc-story US-api-commerce-checkout-switch
// @aidlc-story US-api-commerce-web-parity
// @aidlc-story US-api-commerce-vendor-split-seam

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use std::sync::LazyLock;
use std::sync::atomic::Ordering;

use api::{assert_described, assert_refused, body};
use gp247_shop::storefront::application::unpaid::cancel_overdue;
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use support::buyer::{Buyer, figure, open_ordering};
use support::checkout::{
    Browser, CASH, DOWN, FEE_CENTS, GATEWAY, ONLINE, UP, all_orders, checkout_ready, configure, create, d,
    gateway_calls, gateway_paid, order, placed_status, requests, stock, told,
};
use support::customer::{customer, lock};
use support::storefront::{ROOT, VENDOR, attribute_group, option, product, product_with, promotion, setting};

const KEY: &str = "order-key-0001";
const APP_URL: &str = "https://app.example.com/paid?order=1";

fn with_an_application() -> Application {
    static SECRET: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));
    configure()
        .with_env("GP247_SECRET_KEY", SECRET.as_str())
        .with_env(
            "GP247_PAYMENT_RETURN_URLS",
            "https://app.example.com/paid, myshop://checkout",
        )
        .create()
}

/// A shop open to applications, with a guest who has `qty` mugs in the cart; returns the mug too.
async fn guest_with_mugs(app: &Application, qty: u32) -> (Buyer, String) {
    checkout_ready().await;
    open_ordering().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Buyer::new(app);
    guest.add(&mug, qty).await;
    (guest, mug)
}

/// An order is made once: the same key gives it back, whatever happened to the cart since.
#[laravel::test(app = create)]
async fn a_key_orders_once(app: Application) {
    let (mut guest, mug) = guest_with_mugs(&app, 2).await;
    let (before, _) = stock(&mug).await;
    guest.ready(CASH).await;
    let answer = guest.place_with(KEY, json!({})).await;
    let placed = guest.data(&answer, 201);
    assert_described(&placed, "FrontCheckoutPlaceResult");
    assert_eq!(placed["payment"], json!({ "type": "none" }));
    assert_eq!(
        (
            &placed["order"]["total"],
            &placed["order"]["status"],
            &placed["order"]["currency"]
        ),
        (&json!(13), &json!(1), &json!("USD"))
    );
    let id = placed["order"]["id"].as_str().expect("an id").to_owned();
    let made = order(&id).await;
    assert_eq!(
        (made.channel.as_str(), made.email.as_str(), made.comment.as_str()),
        ("api", "ana@example.com", "Ring twice")
    );
    assert_eq!(stock(&mug).await, (before.clone() - d("2"), d("2")));
    assert_eq!(
        guest.get("/cart").await["line_count"],
        0,
        "what was ordered left the cart"
    );
    assert_eq!(told(), std::slice::from_ref(&id), "plugins hear of it as of any order");

    guest.add(&mug, 1).await;
    for _ in 0..2 {
        let again = guest.place_with(KEY, json!({})).await;
        assert_eq!(guest.data(&again, 200), placed);
    }
    assert_eq!(
        (all_orders().await.len(), guest.get("/cart").await["item_count"].clone()),
        (1, json!(1))
    );
    let elsewhere = guest.place_with(KEY, json!({ "store_id": VENDOR })).await;
    assert_refused(&elsewhere, 409, "idempotency_key_reused");

    // The same key of somebody else is another wish.
    let mut other = Buyer::new(&app);
    other.add(&mug, 1).await;
    other.buy(CASH, KEY).await;
    assert_eq!(all_orders().await.len(), 2);
}

/// A new site, and one just updated, does not order through the API until its owner says so.
#[laravel::test(app = create)]
async fn ordering_waits_for_the_owner(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Buyer::new(&app);
    guest.add(&mug, 1).await;
    guest.ready(CASH).await;
    assert_refused(&guest.place_with(KEY, json!({})).await, 403, "api_checkout_disabled");
    assert!(all_orders().await.is_empty());
    open_ordering().await;
    let answer = guest.place_with(KEY, json!({})).await;
    guest.data(&answer, 201);
}

/// Each thing missing is asked for by name, and nothing is ordered before.
#[laravel::test(app = create)]
async fn what_is_missing_is_named(app: Application) {
    let (mut guest, _) = guest_with_mugs(&app, 1).await;
    let keyless = guest.send("POST", "/checkout/place", Some(json!({})), &[]).await;
    assert_refused(&keyless, 400, "idempotency_key_required");
    assert_refused(
        &guest.place_with("short", json!({})).await,
        400,
        "idempotency_key_required",
    );
    assert_refused(&Buyer::new(&app).place_with(KEY, json!({})).await, 422, "cart_empty");
    assert_refused(&guest.place_with(KEY, json!({})).await, 422, "address_required");
    guest.address(json!({})).await;
    assert_refused(&guest.place_with(KEY, json!({})).await, 422, "shipping_method_required");
    guest.delivery().await;
    assert_refused(&guest.place_with(KEY, json!({})).await, 422, "payment_method_required");
    guest.put("/checkout/payment-method", json!({ "key": CASH })).await;
    let unseen = guest.place_with(KEY, json!({})).await;
    assert_refused(&unseen, 409, "price_changed");
    assert_eq!(
        figure(&body(&unseen)["totals"], "total"),
        8,
        "the totals were never shown"
    );
    assert!(all_orders().await.is_empty());
    let answer = guest.place_with(KEY, json!({})).await;
    guest.data(&answer, 201);
}

/// The order costs what the shopper was told, or is not made: a price or a fee that moved is shown first.
#[laravel::test(app = create)]
async fn nobody_pays_a_price_they_did_not_see(app: Application) {
    let (mut guest, mug) = guest_with_mugs(&app, 1).await;
    guest.ready(CASH).await;
    db::query!("UPDATE gp247_shop_product SET price = 6 WHERE id = {mug}")
        .update()
        .await
        .expect("price");
    let refused = guest.place_with(KEY, json!({})).await;
    assert_refused(&refused, 409, "price_changed");
    assert_described(&body(&refused)["totals"], "CheckoutTotals");
    assert_eq!(figure(&body(&refused)["totals"], "total"), 9);
    FEE_CENTS.store(500, Ordering::SeqCst);
    app.travel(31.minutes());
    let refused = guest.place_with(KEY, json!({})).await;
    assert_refused(&refused, 409, "price_changed");
    assert_eq!(figure(&body(&refused)["totals"], "shipping"), 5);
    let answer = guest.place_with(KEY, json!({})).await;
    assert_eq!(guest.data(&answer, 201)["order"]["total"], 11);
}

/// What can no longer be ordered as it is in the cart is refused, each for its reason; the cart stays.
#[laravel::test(app = create)]
async fn what_cannot_be_ordered_is_refused(app: Application) {
    checkout_ready().await;
    open_ordering().await;
    setting("product_buy_out_of_stock", "0").await;
    let mug = product_with(ROOT, "mug", "Mug", "5", "", 5).await;
    let mut guest = Buyer::new(&app);
    guest.add(&mug, 2).await;
    guest.ready(CASH).await;
    let change = async |minimum: i32, stock: i32, status: i32| {
        db::query!(
            "UPDATE gp247_shop_product SET minimum = {minimum}, stock = {stock}, status = {status} WHERE id = {mug}"
        )
        .update()
        .await
        .expect("change");
    };
    change(3, 5, 1).await;
    let refused = guest.place_with(KEY, json!({})).await;
    assert_refused(&refused, 422, "minimum_not_met");
    assert_eq!(body(&refused)["minimums"], json!({ &mug: 3 }));
    change(0, 1, 1).await;
    assert_refused(&guest.place_with(KEY, json!({})).await, 422, "insufficient_stock");
    change(0, 5, 0).await;
    assert_refused(&guest.place_with(KEY, json!({})).await, 422, "product_unavailable");
    change(0, 5, 1).await;
    assert!(all_orders().await.is_empty());
    assert_eq!(guest.get("/cart").await["item_count"], 2);
}

/// The site and an application order the same goods for the same money: lines, tax, fee, stock.
#[laravel::test(app = create)]
async fn the_site_and_an_application_order_alike(app: Application) {
    checkout_ready().await;
    open_ordering().await;
    let (mug, shirt) = (
        product(ROOT, "mug", "Mug", "5.55").await,
        product(ROOT, "shirt", "Shirt", "19.99").await,
    );
    let size = attribute_group(ROOT, "Size").await;
    let large = option(&shirt, &size, "L", "1.35").await;
    promotion(&shirt, "14.49").await;
    let tax = support::catalog::tax(ROOT, "VAT", "7").await;
    setting("product_tax", &tax).await;
    db::query!("UPDATE gp247_shop_product SET tax_id = 'auto'")
        .update()
        .await
        .expect("taxed");

    let mut site = Browser::new(&app);
    site.add(&mug, "3").await;
    site.post(
        "/cart_add",
        &[("product_id", &shirt), ("qty", "2"), (&format!("attr[{size}]"), &large)],
    )
    .await
    .assert_status(303);
    let by_site = site.buy(CASH).await;

    let mut guest = Buyer::new(&app);
    guest.add(&mug, 3).await;
    let sent = json!({ "product_id": shirt, "qty": 2, "options": { &size: "L" } });
    let answer = guest.send("POST", "/cart/items", Some(sent), &[]).await;
    let cart = guest.data(&answer, 201);
    let totals = guest.ready(CASH).await;
    let answer = guest.place_with(KEY, json!({})).await;
    let placed = guest.data(&answer, 201);
    let by_app = order(placed["order"]["id"].as_str().expect("id")).await;

    let figures = |order: &support::checkout::Order| {
        (
            order.subtotal.clone(),
            order.tax.clone(),
            order.shipping.clone(),
            order.total.clone(),
            order.balance.clone(),
        )
    };
    assert_eq!(figures(&by_site), figures(&by_app));
    assert!(by_app.tax > d("0"));
    let number = |amount: &laravel::numeric::Decimal| json!(amount.to_f64());
    assert_eq!(figure(&totals, "total"), number(&by_app.total));
    assert_eq!(cart["stores"][0]["subtotal"], number(&by_app.subtotal));
    let lines = async |id: &str| -> Vec<(String, String, String, String, String, String)> {
        db::query!(
            "SELECT product_id, qty::text, price::text, total_price::text, tax::text, COALESCE(attribute, '')
             FROM gp247_shop_order_detail WHERE order_id = {id} ORDER BY product_id"
        )
        .select_as()
        .await
        .expect("lines")
    };
    assert_eq!(lines(&by_site.id).await, lines(&by_app.id).await);
    assert_eq!(stock(&mug).await.1, d("6"));
    assert_eq!(told(), [by_site.id, by_app.id]);
}

/// Paying online opens the gateway's page; the order is paid when the gateway says so, and the payer comes back to the application
/// only where the owner allows it.
#[laravel::test(app = with_an_application)]
async fn an_order_is_paid_at_the_gateway(app: Application) {
    let (mut guest, _) = guest_with_mugs(&app, 1).await;
    guest.ready(ONLINE).await;
    let answer = guest.place_with(KEY, json!({ "return_url": APP_URL })).await;
    let placed = guest.data(&answer, 201);
    assert_described(&placed, "FrontCheckoutPlaceResult");
    assert_eq!(placed["payment"]["type"], "hosted");
    assert!(
        placed["payment"]["url"]
            .as_str()
            .is_some_and(|url| url.starts_with("https://pay.example/")),
        "{placed}"
    );
    let id = placed["order"]["id"].as_str().expect("id").to_owned();
    assert_eq!(placed_status(&id).await, "waiting", "its messages wait for the money");

    let back = gateway_calls()[0].1.replace("http://localhost", "");
    let returned = app.get(&back).await;
    assert_eq!(
        (returned.status().as_u16(), returned.header("location")),
        (303, Some(APP_URL))
    );
    app.get(back.split('?').next().expect("the page")).await.assert_ok();

    let access = placed["access_token"].as_str().expect("a guest's code").to_owned();
    let status = format!("/orders/{id}/payment");
    let read = async |code: &str| guest.send("GET", &status, None, &[("x-order-access", code)]).await;
    let waiting = read(&access).await;
    assert_described(&body(&waiting)["data"], "FrontOrdersPaymentResult");
    assert_eq!(
        body(&waiting)["data"]["payment"],
        json!({ "type": "hosted", "status": "unpaid" })
    );
    assert!(
        !waiting.text().contains("Main St") && !waiting.text().contains("ana@"),
        "nobody is named"
    );
    gateway_paid(requests(&id).await[0].0, "8").await;
    let paid = body(&read(&access).await)["data"].clone();
    assert_eq!(
        (
            &paid["payment"]["status"],
            &paid["order"]["balance"],
            &paid["order"]["received"]
        ),
        (&json!("paid"), &json!(0), &json!(8))
    );
    for wrong in ["", "00", &access.replace(|c: char| c.is_ascii_digit(), "0")] {
        assert_refused(&read(wrong).await, 404, "not_found");
    }
    let again = guest.place_with(KEY, json!({})).await;
    assert_eq!(
        guest.data(&again, 200)["payment"],
        json!({ "type": "hosted", "url": null }),
        "nothing is owed"
    );
}

/// An address nobody listed is ignored; a gateway that is down leaves the order, and the same key asks again.
#[laravel::test(app = with_an_application)]
async fn a_gateway_that_is_down_is_asked_again(app: Application) {
    let (mut guest, _) = guest_with_mugs(&app, 1).await;
    guest.ready(ONLINE).await;
    GATEWAY.store(DOWN, Ordering::SeqCst);
    let evil = json!({ "return_url": "https://evil.example/paid" });
    let answer = guest.place_with(KEY, evil.clone()).await;
    let placed = guest.data(&answer, 201);
    assert_eq!(placed["payment"], json!({ "type": "hosted", "url": null }));
    GATEWAY.store(UP, Ordering::SeqCst);
    let answer = guest.place_with(KEY, evil).await;
    assert!(guest.data(&answer, 200)["payment"]["url"].is_string());
    let back = gateway_calls()
        .last()
        .expect("a call")
        .1
        .replace("http://localhost", "");
    app.get(&back).await.assert_ok();
    assert_eq!(all_orders().await.len(), 1);
}

/// A customer reads and calls off their own orders, a guest the one their code opens; the goods go back to stock.
#[laravel::test(app = with_an_application)]
async fn an_unpaid_order_can_be_called_off(app: Application) {
    let (mut guest, mug) = guest_with_mugs(&app, 1).await;
    customer("ana@example.com").await;
    customer("bo@example.com").await;
    let (mut ana, bo) = (
        Buyer::of(&app, "ana@example.com").await,
        Buyer::of(&app, "bo@example.com").await,
    );
    let (full, _) = stock(&mug).await;
    let placed = guest.buy(ONLINE, KEY).await;
    let (id, access) = (
        placed["order"]["id"].as_str().expect("id").to_owned(),
        placed["access_token"].as_str().expect("code").to_owned(),
    );
    let cancel = format!("/orders/{id}/cancel");
    assert_refused(&guest.send("POST", &cancel, None, &[]).await, 404, "not_found");
    for _ in 0..2 {
        let answer = guest.send("POST", &cancel, None, &[("x-order-access", &access)]).await;
        let told = guest.data(&answer, 200);
        assert_described(&told, "FrontOrdersCancelResult");
        assert_eq!(told["order"]["status"], 4);
    }
    assert_eq!(stock(&mug).await.0, full);
    assert_eq!(requests(&id).await[0].1, "cancelled");
    let again = guest.place_with(KEY, json!({})).await;
    assert_eq!(
        guest.data(&again, 200)["payment"]["url"],
        Value::Null,
        "a canceled order asks for no money"
    );

    ana.add(&mug, 1).await;
    let placed = ana.buy(CASH, KEY).await;
    assert!(placed.get("access_token").is_none(), "a customer needs no code");
    let mine = format!("/member/orders/{}", placed["order"]["id"].as_str().expect("id"));
    let status = ana.get(&format!("{mine}/payment")).await;
    assert_described(&status, "FrontMemberOrdersPaymentResult");
    assert_eq!(status["payment"], json!({ "type": "none", "status": "unpaid" }));
    for (method, path) in [("GET", format!("{mine}/payment")), ("POST", format!("{mine}/cancel"))] {
        assert_refused(&bo.send(method, &path, None, &[]).await, 404, "not_found");
        assert_refused(&guest.send(method, &path, None, &[]).await, 401, "unauthenticated");
    }
    let answer = ana.send("POST", &format!("{mine}/cancel"), None, &[]).await;
    assert_eq!(ana.data(&answer, 200)["order"]["status"], 4);
}

/// An order that is paid, in the hands of the shop, or made on the site is not an application's to call off.
#[laravel::test(app = with_an_application)]
async fn an_order_in_hand_is_not_called_off(app: Application) {
    let (mut guest, mug) = guest_with_mugs(&app, 1).await;
    customer("ana@example.com").await;
    let placed = guest.buy(ONLINE, KEY).await;
    let (id, access) = (
        placed["order"]["id"].as_str().expect("id").to_owned(),
        placed["access_token"].as_str().expect("code").to_owned(),
    );
    gateway_paid(requests(&id).await[0].0, "2").await;
    let refused = guest
        .send(
            "POST",
            &format!("/orders/{id}/cancel"),
            None,
            &[("x-order-access", &access)],
        )
        .await;
    assert_refused(&refused, 409, "order_not_cancellable");

    guest.add(&mug, 1).await;
    let placed = guest.buy(CASH, "order-key-0002").await;
    let (id, access) = (
        placed["order"]["id"].as_str().expect("id").to_owned(),
        placed["access_token"].as_str().expect("code").to_owned(),
    );
    db::query!("UPDATE gp247_shop_order SET status = 2 WHERE id = {id}")
        .update()
        .await
        .expect("taken up");
    let refused = guest
        .send(
            "POST",
            &format!("/orders/{id}/cancel"),
            None,
            &[("x-order-access", &access)],
        )
        .await;
    assert_refused(&refused, 409, "order_not_cancellable");

    let mut site = Browser::of(&app, "ana@example.com").await;
    site.add(&mug, "1").await;
    let on_site = site.buy(CASH).await;
    let ana = Buyer::of(&app, "ana@example.com").await;
    let refused = ana
        .send("POST", &format!("/member/orders/{}/cancel", on_site.id), None, &[])
        .await;
    assert_refused(&refused, 409, "order_not_cancellable");
}

/// An order of an application nobody paid gives its goods back like any other.
#[laravel::test(app = with_an_application)]
async fn a_forgotten_order_is_canceled(app: Application) {
    let (mut guest, _) = guest_with_mugs(&app, 1).await;
    let id = guest.buy(ONLINE, KEY).await["order"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    db::query!("UPDATE gp247_payment_request SET created_at = created_at - interval '3 days' WHERE subject_id = {id}")
        .update()
        .await
        .expect("long ago");
    app.travel(3.days());
    assert_eq!(cancel_overdue().await.expect("run").canceled, 1);
    assert_eq!(order(&id).await.status, 4);
}

/// The server stopped after the order and before the cart: the next request to order clears it, whatever its key.
#[laravel::test(app = create)]
async fn a_cart_left_behind_is_cleared_by_the_next_request(app: Application) {
    let (mut guest, mug) = guest_with_mugs(&app, 1).await;
    guest.ready(CASH).await;
    let rows: Vec<(String, String, String)> =
        db::query!("SELECT identifier, instance, content FROM gp247_shop_shoppingcart")
            .select_as()
            .await
            .expect("rows");
    let answer = guest.place_with(KEY, json!({})).await;
    let id = guest.data(&answer, 201)["order"]["id"].clone();
    let token: String = db::query!("SELECT checkout_token FROM gp247_shop_order")
        .scalar()
        .await
        .expect("read")
        .expect("token");
    let token = token.trim_start_matches("api:");
    for (identifier, instance, content) in rows {
        let mut kept: Value = serde_json::from_str(&content).expect("json");
        if instance == "api_checkout" {
            kept["gp247_checkout"]["stores"][ROOT]["token"] = json!(token);
        }
        let kept = kept.to_string();
        db::query!(
            "INSERT INTO gp247_shop_shoppingcart (identifier, instance, content, store_id, created_at, updated_at)
             VALUES ({identifier}, {instance}, {kept}, {ROOT}, now(), now())
             ON CONFLICT (identifier, instance, store_id) DO UPDATE SET content = EXCLUDED.content"
        )
        .insert()
        .await
        .expect("as before the order");
    }
    assert_eq!(guest.get("/cart").await["line_count"], 1);
    assert_refused(&guest.place_with("another-key-01", json!({})).await, 422, "cart_empty");
    assert_eq!(
        all_orders().await.len(),
        1,
        "another key does not order the same goods again"
    );
    assert_eq!(guest.get("/cart").await["line_count"], 0);
    let again = guest.place_with(KEY, json!({})).await;
    assert_eq!(guest.data(&again, 200)["order"]["id"], id);
    guest.add(&mug, 1).await;
}

/// A customer locked meanwhile orders nothing; the address they asked to keep goes into their book.
#[laravel::test(app = create)]
async fn a_customer_orders_for_themselves(app: Application) {
    let (_, mug) = guest_with_mugs(&app, 1).await;
    let id = customer("ana@example.com").await;
    let mut ana = Buyer::of(&app, "ana@example.com").await;
    ana.add(&mug, 1).await;
    ana.ready(CASH).await;
    ana.address(json!({ "save_address": true })).await;
    let answer = ana.place_with(KEY, json!({})).await;
    let placed = ana.data(&answer, 201);
    assert_eq!(order(placed["order"]["id"].as_str().expect("id")).await.customer_id, id);
    assert_eq!(ana.get("/member/address/list").await.as_array().map(Vec::len), Some(2));
    ana.add(&mug, 1).await;
    ana.ready(CASH).await;
    lock(&id).await;
    assert_refused(
        &ana.place_with("order-key-0002", json!({})).await,
        401,
        "unauthenticated",
    );
    assert_eq!(all_orders().await.len(), 1);
}

/// Ordering has its own, smaller limit, counted by network for guests: a new cart buys no new tries.
#[laravel::test(app = with_a_small_limit)]
async fn orders_come_at_a_human_pace(app: Application) {
    app.freeze_time();
    let (guest, mug) = guest_with_mugs(&app, 1).await;
    for _ in 0..2 {
        assert_refused(&guest.place_with(KEY, json!({})).await, 422, "address_required");
    }
    let mut next = Buyer {
        cart: None,
        ..guest.clone()
    };
    next.add(&mug, 1).await;
    assert_refused(&next.place_with(KEY, json!({})).await, 429, "too_many_attempts");
}

fn with_a_small_limit() -> Application {
    configure().with_env("GP247_API_CHECKOUT_THROTTLE", "2").create()
}
