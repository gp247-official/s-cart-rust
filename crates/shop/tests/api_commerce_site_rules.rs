//! Feature-Test: an application is no way around what the site asks of everybody: a captcha at the checkout, a store that is open, and
//! a confirmed address of e-mail.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-place-order
// @aidlc-story US-CMP-api-customer-email-verification
// @aidlc-story US-DEP-005

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use std::sync::Arc;

use api::assert_refused;
use gp247_core::admin_shell::AdminStore;
use gp247_core::admin_shell::application::store_info::set_active;
use gp247_core::plugin_manager::application::capabilities::{
    CaptchaCapability, CaptchaProvider, CaptchaWidget, ProviderOwner, RegisteredProvider, register_provider,
};
use gp247_core::plugin_manager::application::kinds::KindFuture;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use serde_json::json;
use support::buyer::{Buyer, open_ordering};
use support::checkout::{CASH, all_orders, checkout_ready, configure, create};
use support::customer::{PASSWORD, customer};
use support::storefront::{ROOT, product, setting};

/// A captcha whose answer is `42`.
struct Sum;

impl CaptchaProvider for Sum {
    fn widget<'a>(&'a self, _page: &'a str) -> KindFuture<'a, Option<CaptchaWidget>> {
        Box::pin(async {
            Some(CaptchaWidget {
                html: "<input>".into(),
                field: "sum-captcha".into(),
            })
        })
    }

    fn verify<'a>(&'a self, response: &'a str, _ip: Option<&'a str>) -> KindFuture<'a, bool> {
        Box::pin(async move { response == "42" })
    }
}

/// Registers it the way a plugin crate does.
struct Captchas;

impl ServiceProvider for Captchas {
    fn config(&self, config: &mut Config, _env: &Env) {
        let provider: Arc<dyn CaptchaProvider> = Arc::new(Sum);
        let sum = RegisteredProvider {
            id: "Sum".into(),
            owner: ProviderOwner::Core,
            spec_version: 1,
            order: 0,
            provider,
        };
        register_provider::<CaptchaCapability>(config, sum).expect("the captcha registers");
    }

    fn register(&self, _app: &mut Registrar) {}
}

fn with_a_captcha() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(Captchas);
        })
        .create()
}

/// A guarded checkout asks applications too; an order that was made is told again without a new answer.
#[laravel::test(app = with_a_captcha)]
async fn a_guarded_checkout_asks_applications_too(app: Application) {
    checkout_ready().await;
    open_ordering().await;
    for (name, value) in [
        ("captcha_mode", "1"),
        ("captcha_page", r#"["checkout"]"#),
        ("captcha_method", "Sum"),
    ] {
        setting(name, value).await;
    }
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Buyer::new(&app);
    guest.add(&mug, 1).await;
    guest.ready(CASH).await;
    assert_eq!(
        guest.get("/checkout").await["captcha"],
        json!({ "field": "sum-captcha" })
    );
    for wrong in [json!({}), json!({ "sum-captcha": "41" })] {
        let answer = guest.place_with("captcha-key-1", wrong).await;
        assert_refused(&answer, 422, "validation_failed");
        assert!(answer.text().contains("captcha_field"), "{}", answer.text());
    }
    assert!(all_orders().await.is_empty());
    let answer = guest.place_with("captcha-key-1", json!({ "sum-captcha": "42" })).await;
    let made = guest.data(&answer, 201);
    let again = guest.place_with("captcha-key-1", json!({})).await;
    assert_eq!(guest.data(&again, 200)["order"]["id"], made["order"]["id"]);
}

/// A closed store sells nothing and lets nobody new in; an order that was made stays within reach.
#[laravel::test(app = create)]
async fn a_closed_store_sells_nothing_to_applications(app: Application) {
    checkout_ready().await;
    open_ordering().await;
    customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut ana = Buyer::of(&app, "ana@example.com").await;
    ana.add(&mug, 2).await;
    let order = ana.buy(CASH, "before-closing").await["order"]["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    ana.add(&mug, 1).await;
    ana.ready(CASH).await;
    set_active(&AdminStore::root(), false).await.expect("close");

    for (method, path) in [
        ("GET", "/cart"),
        ("POST", "/cart/items"),
        ("GET", "/checkout"),
        ("PUT", "/checkout/address"),
    ] {
        let answer = ana.send(method, path, (method != "GET").then(|| json!({})), &[]).await;
        assert_refused(&answer, 503, "store_maintenance");
    }
    assert_refused(
        &ana.place_with("while-closed-1", json!({})).await,
        503,
        "store_maintenance",
    );
    let stranger = Buyer::new(&app);
    let sign_in = json!({ "email": "ana@example.com", "password": PASSWORD });
    for path in ["/login", "/register"] {
        assert_refused(
            &stranger.send("POST", path, Some(sign_in.clone()), &[]).await,
            503,
            "store_maintenance",
        );
    }
    assert_eq!(all_orders().await.len(), 1);
    let again = ana.place_with("before-closing", json!({})).await;
    assert_eq!(ana.data(&again, 200)["order"]["id"], json!(order), "told again");
    ana.get(&format!("/member/orders/{order}/payment")).await;
    ana.get("/member/profile").await;
}

/// Where the store asks for a confirmed address, an account without one sees who it is and asks for the letter, and no more.
#[laravel::test(app = create)]
async fn an_unconfirmed_account_is_held_as_on_the_site(app: Application) {
    checkout_ready().await;
    let id = customer("ana@example.com").await;
    let mut ana = Buyer::of(&app, "ana@example.com").await;
    setting("customer_verify", "1").await;
    db::query!("UPDATE gp247_shop_customer SET email_verified_at = NULL WHERE id = {id}")
        .update()
        .await
        .expect("unconfirmed");
    for (method, path) in [
        ("PUT", "/member/profile"),
        ("PUT", "/member/password"),
        ("GET", "/member/address/list"),
        ("POST", "/member/address"),
        ("GET", "/member/order/list"),
        ("GET", "/member/orders/O-1/payment"),
    ] {
        let answer = ana.send(method, path, (method != "GET").then(|| json!({})), &[]).await;
        assert_refused(&answer, 403, "email_not_verified");
    }
    ana.get("/member/profile").await;
    ana.get("/member/sessions").await;
    let asked = ana.send("POST", "/member/email/verify", Some(json!({})), &[]).await;
    assert_eq!(asked.status().as_u16(), 200, "{}", asked.text());
}
