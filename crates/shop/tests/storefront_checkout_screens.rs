//! Feature-Test: every page of a purchase is drawn by the base screens in each language the shop ships with, with no text
//! left untranslated, one heading, forms that post without scripts — and never kept by a shared cache nor listed by
//! search engines. With the language in the address, the purchase stays in it from the cart to the order.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-LW-006
// @aidlc-adr ADR-storefront-checkout-draft-and-steps

mod support;

use std::sync::{Arc, LazyLock};

use gp247_shop::payment_request::application::gateway_flow::issue_link;
use gp247_shop::payment_request::application::public_link::LinkCipher;
use gp247_shop::payment_request::application::records::find_request;
use gp247_shop::payment_request::application::service::PaymentContext;
use gp247_shop::payment_request::infrastructure::seed::seed_payment_request;
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use support::checkout::{Browser, CASH, ONLINE, checkout_ready, field};
use support::customer::customer;
use support::storefront::{ROOT, product, setting};

/// The address of an order is read in one order everywhere, from the city to the street, as the shop reads it.
#[laravel::test(app = support::checkout::create)]
async fn an_address_is_read_the_same_everywhere(app: Application) {
    const LINE: &str = "Austin, North, 1 Main St, Floor 2";
    checkout_ready().await;
    for field in ["customer_city", "customer_district", "customer_address2"] {
        setting(field, "1").await;
    }
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "1").await;
    guest
        .address(&[("city", "Austin"), ("district", "North"), ("address2", "Floor 2")])
        .await;
    guest.delivery().await;
    guest.payment(CASH).await;
    guest.get("/checkout-confirm").await.assert_see(LINE);
    let confirmed = guest.confirmation().await;
    let placed = guest.place(&confirmed).await;
    guest.get(&support::checkout::goes_to(&placed)).await.assert_see(LINE);
}

/// The checkout application with a secret key: the links of payment requests are encrypted with it.
fn with_key() -> Application {
    static KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));
    support::checkout::configure()
        .with_env("GP247_SECRET_KEY", KEY.as_str())
        .create()
}

/// The first text key printed instead of its text, if any. Addresses and field names are not text.
fn untranslated(html: &str) -> Option<String> {
    ["checkout.", "cart.", "order.", "customer.", "front."]
        .iter()
        .find_map(|group| {
            html.match_indices(group).find_map(|(at, _)| {
                let starts = html[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c == '>' || c == ' ' || c == '\n');
                let key: String = html[at..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || "._".contains(*c))
                    .collect();
                (starts && key.len() > group.len()).then_some(key)
            })
        })
}

/// `page` is drawn for `area`: private, not indexed, one heading, no key left, forms protected.
fn drawn(page: &Arc<TestResponse>, area: &str) {
    page.assert_ok()
        .assert_header("cache-control", "no-store, private")
        .assert_see(&format!(r#"data-testid="{area}""#))
        .assert_see("noindex");
    let html = page.text();
    assert_eq!(html.matches("<h1").count(), 1, "{area}");
    assert_eq!(untranslated(&html), None, "{area} shows an untranslated text");
    let forms = html.matches(r#"<form method="post""#).count();
    assert!(
        html.matches(r#"name="_token""#).count() >= forms,
        "{area}: a form without its token"
    );
}

/// The store speaks `language`.
async fn speaks(language: &str) {
    db::query!(
        "INSERT INTO gp247_admin_language (name, code, status, sort)
         SELECT {language}, {language}, 1, 1 WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language WHERE code = {language})"
    )
    .insert()
    .await
    .expect("language");
    db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code = {language}")
        .update()
        .await
        .expect("language on");
    db::query!("UPDATE gp247_admin_store SET language = {language} WHERE id = '1'")
        .update()
        .await
        .expect("store language");
}

/// Names product `PRD-mug` in `language`: a product without a text in the language of the page is not sold there.
async fn named_in(language: &str) {
    db::query!(
        "INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
         VALUES ('PRD-mug', {language}, 'Mug', '', '', '') ON CONFLICT DO NOTHING"
    )
    .insert()
    .await
    .expect("product text");
}

/// Walks a whole purchase of a customer, every page drawn in `language`; `phrase` is on the confirmation page.
async fn walk(app: &Application, language: &str, phrase: &str) {
    checkout_ready().await;
    seed_payment_request().await.expect("texts of the payment page");
    speaks(language).await;
    product(ROOT, "mug", "Mug", "5").await;
    named_in(language).await;
    customer("ana@example.com").await;
    let mut ana = Browser::of(app, "ana@example.com").await;
    ana.add("PRD-mug", "1").await;
    drawn(&ana.get("/checkout").await, "storefront-checkout");
    ana.address(&[("first_name", ""), ("email", "x")]).await;
    drawn(&ana.get("/checkout").await, "storefront-checkout");
    ana.address(&[]).await;
    drawn(
        &ana.get("/checkout?step=shipping").await,
        "storefront-checkout-shipping-form",
    );
    ana.delivery().await;
    drawn(
        &ana.get("/checkout?step=payment").await,
        "storefront-checkout-payment-form",
    );
    ana.payment(ONLINE).await;
    let confirm = ana.get("/checkout-confirm").await;
    drawn(&confirm, "storefront-confirm");
    confirm.assert_see(phrase);
    let placed = ana.buy(CASH).await;
    drawn(
        &ana.get(&format!("/order-success?order={}", placed.id)).await,
        "storefront-order-success",
    );
    drawn(&ana.get("/customer/order-list").await, "storefront-orders");
    ana.add("PRD-mug", "1").await;
    let online = ana.buy(ONLINE).await;
    let page = ana.get(&format!("/customer/order-detail/{}", online.id)).await;
    page.assert_ok();
    assert_eq!(untranslated(&page.text()), None);
    drawn(
        &ana.get(&pay_link(&online.id).await).await,
        "payment-request-pay-summary",
    );
}

/// The address of the payment page of the request of order `id`.
async fn pay_link(id: &str) -> String {
    let context = PaymentContext::load().await.expect("payment context");
    let request = find_request(support::checkout::requests(id).await[0].0, None)
        .await
        .expect("database")
        .expect("request");
    let cipher = laravel::resolve::<LinkCipher>().await.expect("link cipher");
    let token = issue_link(&context, &cipher, &request, "admin-1")
        .await
        .expect("database")
        .expect("link");
    format!("/pay/{token}")
}

#[laravel::test(app = with_key)]
async fn a_purchase_is_drawn_in_english(app: Application) {
    walk(&app, "en", "Place the order").await;
}

#[laravel::test(app = with_key)]
async fn a_purchase_is_drawn_in_vietnamese(app: Application) {
    walk(&app, "vi", "Đặt hàng").await;
}

#[laravel::test(app = with_key)]
async fn a_purchase_is_drawn_in_japanese(app: Application) {
    walk(&app, "ja", "注文を確定する").await;
}

/// The application with the language in storefront addresses.
fn with_language_in_addresses() -> Application {
    support::checkout::configure()
        .with_env("GP247_SEO_LANG", "true")
        .create()
}

/// Every step leads to the next one in the language of the page.
#[laravel::test(app = with_language_in_addresses)]
async fn the_purchase_stays_in_the_language_of_the_address(app: Application) {
    checkout_ready().await;
    db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code IN ('en', 'vi')")
        .update()
        .await
        .expect("languages");
    product(ROOT, "mug", "Mug", "5").await;
    named_in("vi").await;
    let mut guest = Browser::new(&app);
    let leads = |response: &Arc<TestResponse>, path: &str| {
        assert_eq!(response.status(), 303);
        let to = response.header("location").unwrap_or_default().to_string();
        assert!(to.contains(&format!("/vi/{path}")), "{to}");
    };
    guest
        .post("/vi/cart_add", &[("product_id", "PRD-mug"), ("qty", "1")])
        .await;
    let address = [
        ("step", "address"),
        ("first_name", "Ana"),
        ("last_name", "Lee"),
        ("email", "ana@example.com"),
        ("phone", "0901234567"),
        ("address1", "1 Main St"),
        ("country", "US"),
    ];
    leads(
        &guest.post("/vi/checkout-process", &address).await,
        "checkout.html?step=shipping",
    );
    let page = guest.get("/vi/checkout.html?step=shipping").await;
    let rate = field(&page.text(), "shippingMethod");
    let next = guest
        .post(
            "/vi/checkout-process",
            &[("step", "shipping"), ("shippingMethod", &rate)],
        )
        .await;
    leads(&next, "checkout.html?step=payment");
    let next = guest
        .post("/vi/checkout-process", &[("step", "payment"), ("paymentMethod", CASH)])
        .await;
    leads(&next, "checkout-confirm.html");
    let html = guest.get("/vi/checkout-confirm.html").await.text();
    let (token, mark) = (field(&html, "checkout_token"), field(&html, "quote_mark"));
    let placed = guest
        .post("/vi/order-add", &[("checkout_token", &token), ("quote_mark", &mark)])
        .await;
    leads(&placed, "order-success.html?order=");
}
