//! Feature-Test: customers sign in and out of the storefront next to the administrators of the same browser; a locked
//! customer is signed out everywhere at once, and nothing tells a stranger which addresses have an account.
// @aidlc-unit storefront
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-adr ADR-storefront-customer-session-guard

mod support;

use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::customer::{PASSWORD, customer, customers_ready, is_signed_in, lock, sign_in, signed_in};
use support::storefront::{ROOT, product};

/// Signing in opens the account, under a new session id, and the pages greet the customer.
#[laravel::test(app = support::customer::create)]
async fn a_customer_signs_in_and_opens_their_account(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;

    app.get("/customer/login")
        .await
        .assert_ok()
        .assert_see(r#"data-testid="storefront-login-submit""#);
    let visit = signed_in(&app, "ANA@example.com").await;

    visit.assert_header_contains("location", "/customer");
    app.get("/customer")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_header("cache-control", "no-store, private")
        .assert_see(r#"data-testid="storefront-account-name">Ana Lee"#)
        .assert_see(r#"data-testid="storefront-visitor-account">Ana Lee"#);
    app.get("/customer/login")
        .with_cookies_from(&visit)
        .await
        .assert_status(303);
}

/// A wrong password, an unknown address and a locked account get one and the same answer, and what was typed comes
/// back without the password.
#[laravel::test(app = support::customer::create)]
async fn a_refused_sign_in_never_tells_why(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let locked = customer("locked@example.com").await;
    lock(&locked).await;

    let mut answers = Vec::new();
    for (email, password) in [
        ("ana@example.com", "wrong-password"),
        ("nobody@example.com", PASSWORD),
        ("locked@example.com", PASSWORD),
    ] {
        let refused = sign_in(&app, email, password).await;
        refused
            .assert_status(303)
            .assert_session_missing("_auth.customer")
            .assert_session_missing("gp247_storefront_form.old.password");
        let page = app.get("/customer/login").with_cookies_from(&refused).await;
        page.assert_ok().assert_see(&format!("value=\"{email}\""));
        assert!(!page.text().contains(password), "the password is never shown again");
        answers.push(
            refused
                .session("gp247_storefront_form.errors")
                .map(|errors| errors.to_string()),
        );
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[1], answers[2]);
    assert!(
        answers[0]
            .as_ref()
            .is_some_and(|errors| errors.contains("do not match"))
    );
}

/// A blank form is refused before any account is looked up: customers without an address are never found by a blank one.
#[laravel::test(app = support::customer::create)]
async fn a_blank_address_signs_nobody_in(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    db::query!("UPDATE gp247_shop_customer SET email = NULL WHERE id = {id}")
        .update()
        .await
        .unwrap();

    let refused = sign_in(&app, "", PASSWORD).await;

    refused
        .assert_status(303)
        .assert_session_missing("_auth.customer")
        .assert_session_present("gp247_storefront_form.errors.email");
}

/// After five attempts in a minute the customer has to wait, even with the right password.
#[laravel::test(app = support::customer::create)]
async fn too_many_attempts_have_to_wait(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    for _ in 0..5 {
        sign_in(&app, "ana@example.com", "wrong-password").await;
    }

    let refused = sign_in(&app, "ana@example.com", PASSWORD).await;

    refused.assert_session_missing("_auth.customer");
    let errors = refused
        .session("gp247_storefront_form.errors.email")
        .unwrap_or_default();
    assert!(errors.to_string().contains("Too many attempts"), "{errors}");
}

/// A customer locked while signed in is a guest at the very next request, on content pages, in the cart and for
/// scripts alike.
#[laravel::test(app = support::customer::create)]
async fn locking_a_customer_signs_them_out_everywhere(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;

    for path in ["/", "/product/mug", "/cart"] {
        let visit = signed_in(&app, "ana@example.com").await;
        lock(&id).await;
        let page = app.get(path).with_cookies_from(&visit).await;
        page.assert_ok()
            .assert_session_missing("_auth.customer")
            .assert_see(r#"data-testid="storefront-visitor-login""#);
        db::query!("UPDATE gp247_shop_customer SET status = 1 WHERE id = {id}")
            .update()
            .await
            .unwrap();
    }

    let visit = signed_in(&app, "ana@example.com").await;
    lock(&id).await;
    app.post("/cart_add")
        .with_cookies_from(&visit)
        .header("accept", "application/json")
        .form([("product_id", mug.as_str())])
        .await
        .assert_ok()
        .assert_session_missing("_auth.customer");
    let saved = db::query!("SELECT COUNT(*) FROM gp247_shop_shoppingcart WHERE identifier = {id}")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(saved, Some(0), "a locked customer's cart is not written to");
}

/// A guest who opens the account signs in first and then lands on the page they wanted; scripts are told where to go.
#[laravel::test(app = support::customer::create)]
async fn a_guest_signs_in_and_returns_to_the_page_they_wanted(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;

    let sent = app.get("/customer/change-password").await;
    sent.assert_status(303)
        .assert_header_contains("location", "/customer/login");
    let back = app
        .post("/customer/login")
        .with_cookies_from(&sent)
        .form([("email", "ana@example.com"), ("password", PASSWORD)])
        .await;
    back.assert_status(303)
        .assert_header("location", "/customer/change-password");

    app.get("/customer")
        .header("hx-request", "true")
        .await
        .assert_status(401)
        .assert_header_present("hx-redirect");
    app.get("/customer")
        .header("accept", "application/json")
        .await
        .assert_status(401)
        .assert_json_path("ok", false);
}

/// Signing out is a form, ends only the customer's part of the session and leaves nothing of theirs on the browser.
#[laravel::test(app = support::customer::create)]
async fn signing_out_leaves_the_administrator_signed_in_and_nothing_of_the_customer(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let full = app
        .post("/cart_add")
        .with_cookies_from(&visit)
        .form([("product_id", mug.as_str())])
        .await;

    app.get("/customer/logout")
        .with_cookies_from(&full)
        .await
        .assert_status(405);
    let who = full.session("_auth.customer").cloned();
    let left = app
        .post("/customer/logout")
        .with_cookies_from(&full)
        .with_session(json!({ "_auth": { "web": { "id": "AU-keep", "fingerprint": "x" }, "customer": who } }))
        .await;

    left.assert_status(303)
        .assert_session_missing("_auth.customer")
        .assert_session_missing("gp247_cart")
        .assert_session_has("_auth.web.id", "AU-keep");
    assert!(!is_signed_in(&app, &left).await);
}

/// "Remember me" signs the customer in again after the session is gone; signing out or a new password ends it.
#[laravel::test(app = support::customer::create)]
async fn a_remembered_browser_signs_in_again_until_the_customer_signs_out(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let visit = app
        .post("/customer/login")
        .form([("email", "ana@example.com"), ("password", PASSWORD), ("remember", "1")])
        .await;
    let cookie = visit.cookie("gp247_customer_remember").expect("remember cookie");
    assert!(!cookie.contains("$2y$"), "the cookie holds no password hash");

    let later = app.get("/customer").cookie("gp247_customer_remember", &cookie).await;
    later.assert_ok().assert_session_present("_auth.customer.id");

    app.post("/customer/logout").with_cookies_from(&later).await;
    app.get("/")
        .cookie("gp247_customer_remember", &cookie)
        .await
        .assert_ok()
        .assert_session_missing("_auth.customer")
        .assert_cookie_expired("gp247_customer_remember");
}
