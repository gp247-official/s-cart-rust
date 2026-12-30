//! Feature-Test: what guards the checkout — the captcha of the shop, a limit on orders per visitor, stores that sell only
//! to signed-in or confirmed customers — and the checks telling the owner when a guard or a payment method is missing.
// @aidlc-unit storefront
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-story US-LW-checkout-payment-note
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-adr ADR-storefront-checkout-draft-and-steps

mod support;

use std::sync::Arc;

use gp247_core::plugin_manager::application::capabilities::{
    CaptchaCapability, CaptchaProvider, CaptchaWidget, ProviderOwner, RegisteredProvider, register_provider,
};
use gp247_core::plugin_manager::application::kinds::KindFuture;
use gp247_core::system_cli::application::health_checks::HealthCheck;
use gp247_core::system_cli::domain::health::HealthLevel;
use gp247_shop::storefront::infrastructure::checks::{CaptchaNotRunningCheck, CheckoutWithoutPaymentCheck};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use support::checkout::{Browser, CASH, all_orders, checkout_ready, configure, goes_to};
use support::customer::customer;
use support::storefront::{ROOT, product, setting};

/// A captcha accepting the answer `42`.
struct Sum;

impl CaptchaProvider for Sum {
    fn widget<'a>(&'a self, _page: &'a str) -> KindFuture<'a, Option<CaptchaWidget>> {
        Box::pin(async {
            Some(CaptchaWidget {
                html: r#"<input name="sum-captcha">"#.into(),
                field: "sum-captcha".into(),
            })
        })
    }

    fn verify<'a>(&'a self, response: &'a str, _ip: Option<&'a str>) -> KindFuture<'a, bool> {
        Box::pin(async move { response == "42" })
    }
}

/// Registers the captcha the way a plugin crate does.
struct Captcha;

impl ServiceProvider for Captcha {
    fn config(&self, config: &mut Config, _env: &Env) {
        register_provider::<CaptchaCapability>(
            config,
            RegisteredProvider {
                id: "Sum".into(),
                owner: ProviderOwner::Core,
                spec_version: 1,
                order: 0,
                provider: Arc::new(Sum),
            },
        )
        .expect("the captcha registers");
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The checkout application with a captcha.
fn create() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(Captcha);
        })
        .create()
}

/// The order button is guarded by the captcha of the shop; a wrong answer orders nothing and the form is there again.
#[laravel::test(app = create)]
async fn a_guarded_order_needs_the_right_answer(app: Application) {
    checkout_ready().await;
    setting("captcha_mode", "1").await;
    setting("captcha_page", r#"["checkout"]"#).await;
    setting("captcha_method", "Sum").await;
    product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add("PRD-mug", "1").await;
    let confirmed = guest.confirm(CASH).await;
    assert!(confirmed.html.contains("sum-captcha"));
    let robot = guest.place(&confirmed).await;
    assert_eq!(goes_to(&robot), "/checkout-confirm");
    guest
        .get("/checkout-confirm")
        .await
        .assert_see("storefront-confirm-captcha-error");
    assert!(all_orders().await.is_empty());
    let person = guest
        .post(
            "/order-add",
            &[
                ("checkout_token", confirmed.token.as_str()),
                ("quote_mark", confirmed.mark.as_str()),
                ("sum-captcha", "42"),
            ],
        )
        .await;
    assert!(goes_to(&person).starts_with("/order-success"));
}

/// A store asking customers to confirm their address lets nobody check out before they did.
#[laravel::test(app = create)]
async fn an_unconfirmed_customer_confirms_before_ordering(app: Application) {
    checkout_ready().await;
    setting("customer_verify", "1").await;
    product(ROOT, "mug", "Mug", "5").await;
    customer("ana@example.com").await;
    let mut ana = Browser::of(&app, "ana@example.com").await;
    ana.add("PRD-mug", "1").await;
    let sent = ana.get("/checkout").await;
    assert!(goes_to(&sent).contains("verif"), "{}", goes_to(&sent));
}

/// One visitor cannot flood the shop with orders.
#[laravel::test(app = create)]
async fn one_visitor_cannot_flood_the_shop(app: Application) {
    checkout_ready().await;
    let mut robot = Browser::new(&app);
    let mut stopped = false;
    for _ in 0..60 {
        if robot.post("/order-add", &[("checkout_token", "x")]).await.status() == 429 {
            stopped = true;
            break;
        }
    }
    assert!(stopped);
    let mut other = Browser::new(&app);
    assert_ne!(other.post("/order-add", &[("checkout_token", "x")]).await.status(), 429);
}

/// A new shop, whose payment plugins are all off, is told that nobody can order there.
#[laravel::test(app = support::customer::create)]
async fn the_owner_is_told_that_no_payment_method_is_on(app: Application) {
    checkout_ready().await;
    let report = CheckoutWithoutPaymentCheck.run().await.unwrap();
    assert_eq!((report.level, report.items.len()), (HealthLevel::Warning, 1));
    setting("use_shipping", "0").await;
    product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add("PRD-mug", "1").await;
    guest.address(&[]).await;
    guest
        .get("/checkout?step=payment")
        .await
        .assert_ok()
        .assert_see("storefront-checkout-no-method");
    setting("use_payment", "0").await;
    assert_eq!(CheckoutWithoutPaymentCheck.run().await.unwrap().level, HealthLevel::Ok);
}

/// With a payment method on there is nothing to tell.
#[laravel::test(app = create)]
async fn a_shop_with_a_payment_method_is_healthy(_app: Application) {
    checkout_ready().await;
    assert_eq!(CheckoutWithoutPaymentCheck.run().await.unwrap().level, HealthLevel::Ok);
}

/// A form said to be guarded by a captcha that does not run is reported, form by form.
#[laravel::test(app = create)]
async fn the_owner_is_told_of_a_captcha_that_does_not_run(_app: Application) {
    checkout_ready().await;
    setting("captcha_mode", "1").await;
    setting("captcha_page", r#"["checkout","register"]"#).await;
    setting("captcha_method", "Removed").await;
    let report = CaptchaNotRunningCheck.run().await.unwrap();
    assert_eq!((report.level, report.items.len()), (HealthLevel::Warning, 2));
    setting("captcha_method", "Sum").await;
    assert_eq!(CaptchaNotRunningCheck.run().await.unwrap().level, HealthLevel::Ok);
}
