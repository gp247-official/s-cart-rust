//! Feature-Test: an application shows and changes a cart — a guest's by the token it was told once, a customer's the same as on
//! the site — at the prices of the shop, and two devices never overwrite each other unseen.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-cart-view
// @aidlc-story US-api-commerce-cart-items
// @aidlc-story US-api-commerce-guest-cart-token
// @aidlc-story US-api-commerce-cart-merge-on-login

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use api::{assert_described, assert_refused, body};
use gp247_shop::api_commerce::application::kept::{ApiVisit, sweep};
use gp247_shop::api_commerce::application::owner::CartOwner;
use gp247_shop::storefront::application::visit::Visit;
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use support::buyer::Buyer;
use support::checkout::{Browser, checkout_ready, create};
use support::customer::{configure, customer, customers_ready};
use support::storefront::{ROOT, attribute_group, option, product, product_with, setting};

/// The only store of `cart`.
fn lines(cart: &Value) -> Vec<Value> {
    cart["stores"][0]["lines"].as_array().cloned().unwrap_or_default()
}

/// Rows of saved carts: `(identifier, instance)`.
async fn rows() -> Vec<(String, String)> {
    db::query!("SELECT identifier, instance FROM gp247_shop_shoppingcart ORDER BY identifier, instance")
        .select_as()
        .await
        .expect("rows")
}

/// A guest gets a token with the first thing they put in, which alone opens the cart again; the site keeps only its digest.
#[laravel::test(app = create)]
async fn a_guest_keeps_a_cart_by_its_token(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Buyer::new(&app);
    let empty = guest.get("/cart").await;
    assert_eq!((&empty["stores"], &empty["line_count"]), (&json!([]), &json!(0)));
    assert!(guest.cart.is_none() && rows().await.is_empty(), "looking costs nothing");

    let cart = guest.add(&mug, 2).await;
    assert_described(&cart, "Cart");
    let token = guest.cart.clone().expect("a token was told");
    assert_eq!(token.len(), 43);
    let line = &lines(&cart)[0];
    assert_eq!(
        (
            &line["product_id"],
            &line["qty"],
            &line["unit_price"],
            &line["line_total"],
            &line["purchasable"],
            &line["reason"]
        ),
        (
            &json!(mug),
            &json!(2),
            &json!(5),
            &json!(10),
            &json!(true),
            &Value::Null
        )
    );
    assert_eq!(
        (&cart["stores"][0]["subtotal"], &cart["item_count"], &cart["currency"]),
        (&json!(10), &json!(2), &json!("USD"))
    );

    let again = guest.send("GET", "/cart", None, &[]).await;
    assert!(again.header("x-cart-token").is_none(), "told once");
    assert_eq!(body(&again)["data"], cart);
    let kept = rows().await;
    assert!(
        kept.iter()
            .all(|(id, _)| id.starts_with("guest:") && !id.contains(&token)),
        "{kept:?}"
    );

    for wrong in ["x".repeat(43), "short".into()] {
        let mut stranger = Buyer {
            cart: Some(wrong),
            ..Buyer::new(&app)
        };
        assert_eq!(stranger.get("/cart").await["line_count"], 0);
        let sent = stranger.cart.clone();
        stranger.add(&mug, 1).await;
        assert_ne!(stranger.cart, sent, "a token nobody was given starts a cart of its own");
    }
}

/// A cart nobody touches for thirty days is gone, and its row is swept away; a customer's stays.
#[laravel::test(app = create)]
async fn a_forgotten_cart_expires(app: Application) {
    checkout_ready().await;
    customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let (mut guest, mut ana) = (Buyer::new(&app), Buyer::of(&app, "ana@example.com").await);
    guest.add(&mug, 1).await;
    guest.address(json!({})).await;
    ana.add(&mug, 1).await;
    ana.address(json!({})).await;
    assert_eq!(rows().await.len(), 4);
    app.travel(29.days());
    assert_eq!(sweep().await.expect("sweep"), 0);
    assert_eq!(guest.get("/cart").await["line_count"], 1);
    app.travel(2.days());
    assert_eq!(guest.get("/cart").await["line_count"], 0);
    assert_eq!(sweep().await.expect("sweep"), 3);
    let left = rows().await;
    assert_eq!(
        left.iter().map(|(_, instance)| instance.as_str()).collect::<Vec<_>>(),
        ["default"]
    );
}

/// Where the store sells to customers only, a guest is asked to sign in; a token nobody has is refused, not taken for a guest.
#[laravel::test(app = create)]
async fn a_store_without_guests_asks_to_sign_in(app: Application) {
    checkout_ready().await;
    customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let strange = Buyer {
        account: Some("gp247_ct_unknown".into()),
        ..Buyer::new(&app)
    };
    assert_refused(&strange.send("GET", "/cart", None, &[]).await, 401, "unauthenticated");
    setting("shop_allow_guest", "0").await;
    let guest = Buyer::new(&app);
    assert_refused(&guest.send("GET", "/cart", None, &[]).await, 401, "login_required");
    let added = guest
        .send("POST", "/cart/items", Some(json!({ "product_id": mug, "qty": 1 })), &[])
        .await;
    assert_refused(&added, 401, "login_required");
    assert!(added.header("x-cart-token").is_none());
    Buyer::of(&app, "ana@example.com").await.add(&mug, 1).await;
}

/// The options of a product are named as its data lists them; what they add is the shop's to say.
#[laravel::test(app = create)]
async fn options_are_chosen_by_name_and_priced_by_the_shop(app: Application) {
    checkout_ready().await;
    let shirt = product(ROOT, "shirt", "Shirt", "10").await;
    let size = attribute_group(ROOT, "Size").await;
    for (name, add) in [("S", "0"), ("XL", "2.5")] {
        option(&shirt, &size, name, add).await;
    }
    let mut guest = Buyer::new(&app);
    let listed = guest.get(&format!("/product/detail/{shirt}")).await;
    assert_eq!(listed["attributes"][0]["options"][1]["value"], "XL");
    for wrong in [
        json!({}),
        json!({ &size: "XXL" }),
        json!({ "999": "XL" }),
        json!("XL"),
        json!({ &size: 5 }),
    ] {
        let refused = guest
            .send(
                "POST",
                "/cart/items",
                Some(json!({ "product_id": shirt, "qty": 1, "options": wrong })),
                &[],
            )
            .await;
        assert_refused(&refused, 422, "validation_failed");
        assert!(body(&refused)["errors"]["options"].is_array(), "{}", body(&refused));
    }
    let chosen = json!({ "product_id": shirt, "qty": "2", "options": { &size: "XL" }, "price": 0.01 });
    let answer = guest.send("POST", "/cart/items", Some(chosen.clone()), &[]).await;
    let cart = guest.data(&answer, 201);
    let line = &lines(&cart)[0];
    assert_eq!((&line["unit_price"], &line["line_total"]), (&json!(12.5), &json!(25)));
    assert_eq!(
        line["options"],
        json!([{ "group_id": size, "name": "XL", "add_price": 2.5 }])
    );
    // The same choice adds up on its line.
    let answer = guest.send("POST", "/cart/items", Some(chosen), &[]).await;
    let cart = guest.data(&answer, 201);
    assert_eq!((lines(&cart).len(), &lines(&cart)[0]["qty"]), (1, &json!(4)));
}

/// Quantities follow the rules of the site; zero takes the line away, and the line of another cart is not there.
#[laravel::test(app = create)]
async fn lines_change_under_the_rules_of_the_site(app: Application) {
    checkout_ready().await;
    setting("product_buy_out_of_stock", "0").await;
    let mug = product_with(ROOT, "mug", "Mug", "5", "", 5).await;
    let mut guest = Buyer::new(&app);
    for (qty, field) in [
        (json!(0), "qty"),
        (json!(-1), "qty"),
        (json!(1.5), "qty"),
        (json!("many"), "qty"),
        (Value::Null, "qty"),
    ] {
        let refused = guest
            .send(
                "POST",
                "/cart/items",
                Some(json!({ "product_id": mug, "qty": qty })),
                &[],
            )
            .await;
        assert_refused(&refused, 422, "validation_failed");
        assert!(body(&refused)["errors"][field].is_array());
    }
    let refused = guest.send("POST", "/cart/items", Some(json!({ "qty": 1 })), &[]).await;
    assert!(body(&refused)["errors"]["product_id"].is_array());
    let missing = guest
        .send(
            "POST",
            "/cart/items",
            Some(json!({ "product_id": "P-none", "qty": 1 })),
            &[],
        )
        .await;
    assert_refused(&missing, 404, "not_found");
    let much = guest
        .send("POST", "/cart/items", Some(json!({ "product_id": mug, "qty": 6 })), &[])
        .await;
    assert_refused(&much, 422, "insufficient_stock");
    assert!(guest.cart.is_none(), "nothing was put in");

    let cart = guest.add(&mug, 2).await;
    let id = lines(&cart)[0]["id"].as_str().expect("an id").to_owned();
    assert!(id.bytes().all(|b| b.is_ascii_hexdigit()), "fits an address: {id}");
    let item = format!("/cart/items/{id}");
    let answer = guest.send("PATCH", &item, Some(json!({ "qty": 5 })), &[]).await;
    assert_eq!(lines(&guest.data(&answer, 200))[0]["qty"], 5);
    assert_refused(
        &guest.send("PATCH", &item, Some(json!({ "qty": 6 })), &[]).await,
        422,
        "insufficient_stock",
    );
    assert_refused(
        &guest.send("PATCH", &item, Some(json!({})), &[]).await,
        422,
        "validation_failed",
    );

    let mut other = Buyer::new(&app);
    other.add(&product(ROOT, "cup", "Cup", "3").await, 1).await;
    for (method, sent) in [("PATCH", Some(json!({ "qty": 1 }))), ("DELETE", None)] {
        assert_refused(&other.send(method, &item, sent, &[]).await, 404, "not_found");
    }
    let answer = guest.send("PATCH", &item, Some(json!({ "qty": 0 })), &[]).await;
    assert_eq!(guest.data(&answer, 200)["stores"], json!([]));
    let cart = guest.add(&mug, 1).await;
    let answer = guest
        .send(
            "DELETE",
            &format!("/cart/items/{}", lines(&cart)[0]["id"].as_str().expect("id")),
            None,
            &[],
        )
        .await;
    assert_eq!(guest.data(&answer, 200)["line_count"], 0);
}

/// A line that cannot be bought any more stays, says why and costs nothing; prices the shop hides are told nowhere.
#[laravel::test(app = create)]
async fn what_cannot_be_bought_stays_with_a_reason(app: Application) {
    checkout_ready().await;
    setting("product_buy_out_of_stock", "0").await;
    let (mug, cup, shirt) = (
        product(ROOT, "mug", "Mug", "5").await,
        product(ROOT, "cup", "Cup", "3").await,
        product(ROOT, "shirt", "Shirt", "10").await,
    );
    let gone = product(ROOT, "pot", "Pot", "7").await;
    let mut guest = Buyer::new(&app);
    for id in [&mug, &cup, &shirt, &gone] {
        guest.add(id, 1).await;
    }
    option(&shirt, &attribute_group(ROOT, "Size").await, "S", "0").await;
    db::query!("UPDATE gp247_shop_product SET stock = 0 WHERE id = {cup}")
        .update()
        .await
        .expect("sold out");
    db::query!("UPDATE gp247_shop_product SET status = 0 WHERE id = {gone}")
        .update()
        .await
        .expect("hidden");
    let cart = guest.get("/cart").await;
    assert_described(&cart, "Cart");
    let told = |id: &str| {
        let line = lines(&cart)
            .into_iter()
            .find(|line| line["product_id"] == id)
            .expect("the line");
        (
            line["purchasable"].clone(),
            line["reason"].clone(),
            line["line_total"].clone(),
        )
    };
    assert_eq!(told(&mug), (json!(true), Value::Null, json!(5)));
    assert_eq!(told(&cup), (json!(false), json!("not_for_sale"), json!(3)));
    assert_eq!(told(&shirt), (json!(false), json!("missing_options"), Value::Null));
    assert_eq!(told(&gone), (json!(false), json!("not_for_sale"), Value::Null));
    assert_eq!(
        (&cart["stores"][0]["subtotal"], &cart["line_count"]),
        (&json!(5), &json!(4))
    );

    setting("product_price", "0").await;
    let hidden = guest.get("/cart").await;
    assert_eq!(hidden["stores"][0]["subtotal"], 0);
    for line in lines(&hidden) {
        assert_eq!(
            (&line["unit_price"], &line["line_total"], &line["purchasable"]),
            (&Value::Null, &Value::Null, &json!(false))
        );
    }
    let refused = guest
        .send("POST", "/cart/items", Some(json!({ "product_id": mug, "qty": 1 })), &[])
        .await;
    assert_refused(&refused, 422, "product_not_for_sale");
}

/// A customer has one cart on the site and in the application.
#[laravel::test(app = create)]
async fn a_customer_has_one_cart_everywhere(app: Application) {
    checkout_ready().await;
    customer("ana@example.com").await;
    let (mug, cup) = (
        product(ROOT, "mug", "Mug", "5").await,
        product(ROOT, "cup", "Cup", "3").await,
    );
    let mut ana = Buyer::of(&app, "ana@example.com").await;
    ana.add(&mug, 2).await;
    assert!(ana.cart.is_none(), "a customer needs no cart token");
    let mut site = Browser::of(&app, "ana@example.com").await;
    site.get("/cart").await.assert_see("Mug");
    site.add(&cup, 1.to_string().as_str()).await;
    let cart = ana.get("/cart").await;
    assert_eq!(lines(&cart).len(), 2, "{cart}");
}

/// Signing in, or opening an account, brings the guest's cart along once, and never pushes out what the customer had.
#[laravel::test(app = create)]
async fn signing_in_brings_the_cart_of_the_guest(app: Application) {
    checkout_ready().await;
    customer("ana@example.com").await;
    let (mug, cup) = (
        product(ROOT, "mug", "Mug", "5").await,
        product(ROOT, "cup", "Cup", "3").await,
    );
    Buyer::of(&app, "ana@example.com").await.add(&mug, 1).await;
    let mut guest = Buyer::new(&app);
    guest.add(&mug, 2).await;
    guest.add(&cup, 1).await;
    let token = guest.cart.clone();
    let signed = guest.sign_in("ana@example.com").await;
    assert_eq!(signed["cart_merge"], json!({ "merged": 2, "dropped": 0 }));
    let cart = guest.get("/cart").await;
    let qty = |id: &str| {
        lines(&cart)
            .iter()
            .find(|line| line["product_id"] == id)
            .map(|line| line["qty"].clone())
    };
    assert_eq!((qty(&mug), qty(&cup)), (Some(json!(3)), Some(json!(1))));

    let mut old = Buyer {
        cart: token.clone(),
        ..Buyer::new(&app)
    };
    assert_eq!(old.get("/cart").await["line_count"], 0, "the guest's cart is over");
    let again = Buyer {
        cart: token,
        ..Buyer::new(&app)
    }
    .sign_in("ana@example.com")
    .await;
    assert_eq!(again["cart_merge"], Value::Null);
    assert_eq!(guest.get("/cart").await["item_count"], 4);

    let mut newcomer = Buyer::new(&app);
    newcomer.add(&cup, 2).await;
    let form = json!({
        "first_name": "Bo", "last_name": "Vu", "email": "bo@example.com", "phone": "0901234568", "address1": "2 Main St",
        "country": "US", "password": "Correct-horse-77", "password_confirmation": "Correct-horse-77",
    });
    let answer = newcomer.send("POST", "/register", Some(form), &[]).await;
    let opened = newcomer.data(&answer, 201);
    assert_eq!(opened["cart_merge"]["merged"], 1, "{opened}");
}

/// A cart holds at most a hundred lines; a guest's lines give way, never those a customer saved.
#[laravel::test(app = create)]
async fn a_cart_holds_a_hundred_lines(app: Application) {
    checkout_ready().await;
    let ana = customer("ana@example.com").await;
    let (mug, cup) = (
        product(ROOT, "mug", "Mug", "5").await,
        product(ROOT, "cup", "Cup", "3").await,
    );
    let line = |n: usize| {
        (
            format!("P-{n}"),
            json!({ "product_id": format!("P-{n}"), "options": {}, "qty": "1", "store_id": ROOT }),
        )
    };
    let full: serde_json::Map<String, Value> = (0..99).map(line).collect();
    let content = json!({ "version": 1, "lines": full }).to_string();
    db::query!(
        "INSERT INTO gp247_shop_shoppingcart (identifier, instance, content, store_id, created_at, updated_at)
         VALUES ({ana}, 'default', {content}, {ROOT}, now(), now())"
    )
    .insert()
    .await
    .expect("a long cart");
    let mut app_of_ana = Buyer::of(&app, "ana@example.com").await;
    app_of_ana.add(&mug, 1).await;
    let refused = app_of_ana
        .send("POST", "/cart/items", Some(json!({ "product_id": cup, "qty": 1 })), &[])
        .await;
    assert_refused(&refused, 422, "cart_line_limit");
    app_of_ana.add(&mug, 1).await;

    let mut guest = Buyer::new(&app);
    guest.add(&cup, 1).await;
    let signed = guest.sign_in("ana@example.com").await;
    assert_eq!(signed["cart_merge"]["merged"], 1);
    assert_eq!(
        signed["cart_merge"]["dropped"], 0,
        "lines no longer sold take no room: {signed}"
    );
}

/// Two devices change the cart at once: the later one is told, and nothing is lost.
#[laravel::test(app = create)]
async fn two_devices_never_overwrite_each_other_unseen(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Buyer::new(&app);
    guest.add(&mug, 1).await;
    let store = gp247_core::kernel::StoreId::root();
    let owner = CartOwner::guest(guest.cart.as_deref().expect("token"));
    let mut slow = ApiVisit::open(owner, &store).await.expect("open");
    guest.add(&mug, 1).await;
    let visit: &dyn Visit = &slow;
    visit.put("gp247_cart", json!({ "version": 1, "lines": {} }));
    assert!(slow.save().await.expect("save").is_err(), "the cart changed meanwhile");
    assert_eq!(guest.get("/cart").await["item_count"], 2);
}

/// A shopper may look and change sixty times a minute, each for themselves.
#[laravel::test(app = with_a_small_limit)]
async fn one_shopper_cannot_hammer_a_cart(app: Application) {
    app.freeze_time();
    customers_ready().await;
    let mut guest = Buyer::new(&app);
    for _ in 0..3 {
        guest.get("/cart").await;
    }
    let refused = guest.send("GET", "/cart", None, &[]).await;
    assert_refused(&refused, 429, "too_many_attempts");
    assert!(refused.header("retry-after").is_some());
    Buyer::new(&app).get("/cart").await;
}

fn with_a_small_limit() -> Application {
    configure().with_env("GP247_API_CART_THROTTLE", "3").create()
}

/// A made-up cart token opens no count of its own.
#[laravel::test(app = with_a_small_limit)]
async fn a_made_up_token_counts_for_its_network(app: Application) {
    app.freeze_time();
    customers_ready().await;
    let stranger = Buyer::new(&app);
    for turn in 0..4 {
        let made_up = Buyer {
            cart: Some(format!("{turn}").repeat(43)),
            ..stranger.clone()
        };
        let answer = made_up.send("GET", "/cart", None, &[]).await;
        assert_eq!(answer.status().as_u16(), if turn < 3 { 200 } else { 429 });
    }
}

/// A page of the site that stayed open changes only its own lines: what the application put in or ordered meanwhile stays so.
#[laravel::test(app = create)]
async fn a_page_left_open_undoes_nothing_of_the_application(app: Application) {
    checkout_ready().await;
    customer("ana@example.com").await;
    let (mug, cup, hat) = (
        product(ROOT, "mug", "Mug", "5").await,
        product(ROOT, "cup", "Cup", "3").await,
        product(ROOT, "hat", "Hat", "9").await,
    );
    let mut site = Browser::of(&app, "ana@example.com").await;
    site.add(&mug, "1").await;
    let mut ana = Buyer::of(&app, "ana@example.com").await;
    let cart = ana.add(&cup, 1).await;
    let mug_line = lines(&cart)
        .into_iter()
        .find(|line| line["product_id"] == mug)
        .expect("the mug");
    let item = format!("/cart/items/{}", mug_line["id"].as_str().expect("id"));
    let answer = ana.send("DELETE", &item, None, &[]).await;
    ana.data(&answer, 200);
    site.add(&hat, "2").await;
    let held: Vec<Value> = lines(&ana.get("/cart").await)
        .iter()
        .map(|line| line["product_id"].clone())
        .collect();
    assert_eq!(held, [json!(cup), json!(hat)]);
}
