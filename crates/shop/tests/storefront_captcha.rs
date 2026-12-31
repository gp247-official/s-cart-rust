//! Feature-Test: the shopkeeper guards storefront forms with a captcha; a form whose captcha is missing or cannot be
//! drawn stays open instead of shutting every customer out. Also the doctor's word on confirmations that never leave.
// @aidlc-unit storefront
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-adr ADR-storefront-checkout-account-php-deviations
// @aidlc-adr ADR-storefront-customer-credentials

mod support;

use std::sync::Arc;

use gp247_core::plugin_manager::application::capabilities::{
    CaptchaCapability, CaptchaProvider, CaptchaWidget, ProviderOwner, RegisteredProvider, register_provider,
};
use gp247_core::plugin_manager::application::kinds::KindFuture;
use gp247_core::system_cli::application::health_checks::HealthCheck;
use gp247_core::system_cli::domain::health::HealthLevel;
use gp247_shop::storefront::application::mail::{AccountMail, AccountMailKind};
use gp247_shop::storefront::infrastructure::checks::VerifyWithoutMailCheck;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::mail;
use laravel::testing::prelude::*;
use support::customer::{PASSWORD, configure, customer, customers_ready, letter_link};
use support::storefront::setting;

/// A captcha accepting the answer `42`, drawn or not.
struct Sum {
    drawn: bool,
}

impl CaptchaProvider for Sum {
    fn widget<'a>(&'a self, page: &'a str) -> KindFuture<'a, Option<CaptchaWidget>> {
        Box::pin(async move {
            self.drawn.then(|| CaptchaWidget {
                html: format!(r#"<input name="sum-captcha" data-page="{page}">"#),
                field: "sum-captcha".into(),
            })
        })
    }

    fn verify<'a>(&'a self, response: &'a str, _ip: Option<&'a str>) -> KindFuture<'a, bool> {
        Box::pin(async move { response == "42" })
    }
}

/// Registers the two captchas the way a plugin crate does.
struct Captchas;

impl ServiceProvider for Captchas {
    fn config(&self, config: &mut Config, _env: &Env) {
        for (id, drawn) in [("Sum", true), ("Blank", false)] {
            register_provider::<CaptchaCapability>(
                config,
                RegisteredProvider {
                    id: id.into(),
                    owner: ProviderOwner::Core,
                    spec_version: 1,
                    order: 0,
                    provider: Arc::new(Sum { drawn }),
                },
            )
            .expect("the captcha registers");
        }
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The customer test application with the two captchas.
fn create() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(Captchas);
        })
        .create()
}

/// Guards `pages` with captcha `method`.
async fn guard(method: &str, pages: &str) {
    customers_ready().await;
    setting("captcha_mode", "1").await;
    setting("captcha_page", pages).await;
    setting("captcha_method", method).await;
}

/// The register form, with the captcha answer when one is given.
fn form(answer: Option<&str>) -> Vec<(&'static str, String)> {
    let mut fields = vec![
        ("first_name", "Ana".to_string()),
        ("last_name", "Lee".to_string()),
        ("email", "ana@example.com".to_string()),
        ("address1", "1 Main St".to_string()),
        ("country", "US".to_string()),
        ("password", PASSWORD.to_string()),
        ("password_confirmation", PASSWORD.to_string()),
    ];
    fields.extend(answer.map(|answer| ("sum-captcha", answer.to_string())));
    fields
}

/// How many customers there are.
async fn customers() -> i64 {
    db::query!("SELECT COUNT(*) FROM gp247_shop_customer WHERE email = 'ana@example.com'")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap_or(0)
}

/// A guarded form shows the captcha and refuses a missing or wrong answer before anything is written.
#[laravel::test(app = create)]
async fn a_guarded_registration_needs_the_right_answer(app: Application) {
    guard("Sum", r#"["register"]"#).await;
    app.get("/customer/register")
        .await
        .assert_ok()
        .assert_see(r#"<input name="sum-captcha" data-page="register">"#);

    for answer in [None, Some(""), Some("41")] {
        let refused = app.post("/customer/register").form(form(answer)).await;
        refused
            .assert_status(303)
            .assert_session_present("gp247_storefront_form.errors.captcha")
            .assert_session_missing("gp247_storefront_form.old.sum-captcha");
        app.get("/customer/register")
            .with_cookies_from(&refused)
            .await
            .assert_see("not a robot");
    }
    assert_eq!(customers().await, 0);

    app.post("/customer/register")
        .form(form(Some("42")))
        .await
        .assert_session_present("_auth.customer.id");
    assert_eq!(customers().await, 1);
}

/// The forgotten password form is guarded on its own: no link leaves without the answer.
#[laravel::test(app = create)]
async fn a_guarded_reset_request_needs_the_right_answer(app: Application) {
    guard("Sum", r#"["forgot"]"#).await;
    customer("ana@example.com").await;
    let mail = mail::fake();
    app.get("/customer/register").await.assert_dont_see("sum-captcha");

    app.post("/customer/password/email")
        .form([("email", "ana@example.com")])
        .await
        .assert_session_present("gp247_storefront_form.errors.captcha");
    assert_eq!(mail.sent::<AccountMail>().len(), 0);

    app.post("/customer/password/email")
        .form([("email", "ana@example.com"), ("sum-captcha", "42")])
        .await;
    assert!(letter_link(&mail, AccountMailKind::Reset).is_some());
}

/// A captcha that is gone, or has nothing to show, guards nothing.
#[laravel::test(app = create)]
async fn a_captcha_that_cannot_be_shown_closes_no_form(app: Application) {
    for method in ["Removed", "Blank"] {
        guard(method, r#"["register"]"#).await;
        app.get("/customer/register")
            .await
            .assert_ok()
            .assert_dont_see("sum-captcha");
    }
    app.post("/customer/register")
        .form(form(None))
        .await
        .assert_session_present("_auth.customer.id");
}

/// The doctor warns about a store asking for confirmations while it sends no messages.
#[laravel::test(app = create)]
async fn the_doctor_names_stores_whose_confirmations_never_leave(_app: Application) {
    customers_ready().await;
    setting("customer_verify", "1").await;
    let report = VerifyWithoutMailCheck.run().await.unwrap();
    assert_eq!(report.level, HealthLevel::Ok);

    setting("email_action_mode", "0").await;

    let report = VerifyWithoutMailCheck.run().await.unwrap();
    assert_eq!(report.level, HealthLevel::Warning);
    assert_eq!(report.items, ["root"]);
}

/// An application answers the same captcha as the form, and is refused by field when it does not.
#[laravel::test(app = create)]
async fn an_application_answers_the_captcha_too(app: Application) {
    guard("Sum", r#"["register","forgot"]"#).await;
    let sent = |answer: &str| {
        let mut fields: serde_json::Map<String, serde_json::Value> = form(None)
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.into()))
            .collect();
        fields.insert("sum-captcha".into(), answer.into());
        serde_json::Value::Object(fields)
    };
    for path in ["register", "password/forgot"] {
        let refused = app.post(format!("/api/v2/front/{path}")).json(sent("41")).await;
        refused.assert_status(422);
        assert!(refused.json()["errors"]["captcha_field"][0].is_string(), "{path}");
    }
    assert_eq!(customers().await, 0);
    app.post("/api/v2/front/register")
        .json(sent("42"))
        .await
        .assert_status(201);
    app.post("/api/v2/front/password/forgot")
        .json(sent("42"))
        .await
        .assert_ok();
}
