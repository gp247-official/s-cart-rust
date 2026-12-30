//! Feature-Test: while the store is in maintenance nobody can fill a cart, order or sign in, customers who were
//! signed in included — but a payment link the store sent keeps working, so a customer halfway through paying is not
//! turned away.
// @aidlc-unit storefront
// @aidlc-story US-DEP-005
// @aidlc-adr ADR-storefront-maintenance-mode

mod support;

use gp247_core::admin_shell::application::store_info::set_active;
use gp247_core::admin_shell::{AdminStore, AdminUser};
use laravel::testing::prelude::*;
use support::customer::{create, customer, customers_ready, signed_in};
use support::storefront::{ROOT, product};

#[laravel::test(app = create)]
async fn customers_cannot_buy_or_sign_in_while_the_store_is_closed(app: Application) {
    customers_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    customer("ana@example.test").await;
    let ana = signed_in(&app, "ana@example.test").await;
    app.get("/customer").with_cookies_from(&ana).await.assert_ok();
    set_active(&AdminStore::root(), false).await.unwrap();

    for path in [
        "/product",
        "/product/mug.html",
        "/cart",
        "/checkout",
        "/customer",
        "/customer/login",
    ] {
        app.get(path).with_cookies_from(&ana).await.assert_status(503);
    }
    app.post("/cart_add")
        .with_cookies_from(&ana)
        .form([("product_id", mug.as_str()), ("qty", "1")])
        .await
        .assert_status(503);
    app.post("/customer/login")
        .form([("email", "ana@example.test"), ("password", support::customer::PASSWORD)])
        .await
        .assert_status(503)
        .assert_session_missing("_auth.customer.id");
    app.post("/order-add")
        .with_cookies_from(&ana)
        .form([("x", "1")])
        .await
        .assert_status(503);
    app.get("/pay/abcdefghijklmnopqrstuvwxyz0123456789")
        .await
        .assert_not_found();

    set_active(&AdminStore::root(), true).await.unwrap();
    app.get("/customer").with_cookies_from(&ana).await.assert_ok();
}

#[laravel::test(app = create)]
async fn an_administrator_can_try_the_shop_before_opening_it(app: Application) {
    customers_ready().await;
    product(ROOT, "mug", "Mug", "5").await;
    let admin = laravel::model::create!(AdminUser {
        id: "AU-tryer",
        username: "tryer",
        password: "Correct-Horse-9",
        name: "Tryer",
        email: "tryer@example.test",
    })
    .await
    .expect("administrator");
    set_active(&AdminStore::root(), false).await.unwrap();
    app.get("/product/mug.html")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("Mug")
        .assert_see("storefront-maintenance-note");
    // WHY: the administrator is not a customer; the account pages must still ask for one.
    app.get("/customer").acting_as(&admin).await.assert_status(303);
}

#[laravel::test(app = create)]
async fn one_browser_signed_in_as_customer_and_administrator_sees_both(app: Application) {
    customers_ready().await;
    laravel::model::create!(AdminUser {
        id: "AU-both",
        username: "both",
        password: "Correct-Horse-9",
        name: "Both",
        email: "both@example.test",
    })
    .await
    .expect("administrator");
    customer("ana@example.test").await;
    let ana = signed_in(&app, "ana@example.test").await;
    let both = app
        .post("/gp247_admin/auth/login")
        .with_cookies_from(&ana)
        .form([("username", "both"), ("password", "Correct-Horse-9")])
        .await;
    both.assert_redirect();
    set_active(&AdminStore::root(), false).await.unwrap();
    app.get("/customer")
        .with_cookies_from(&both)
        .await
        .assert_ok()
        .assert_see("storefront-maintenance-note")
        .assert_see("Ana");
}
