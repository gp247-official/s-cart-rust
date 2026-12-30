//! Helpers of the customer Feature-Tests: customers with a password, signing in through the form, the browser of a
//! visitor and the application with administrators beside customers.

use gp247_core::admin_shell::admin_auth;
use gp247_core::compat_foundation::infrastructure::translations::seed_languages;
use gp247_core::kernel::{StoreId, UlidIdGenerator};
use gp247_shop::storefront::infrastructure::seed::seed_storefront;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::storefront::{setting, shop_ready};

/// Password of every test customer.
pub const PASSWORD: &str = "Correct-horse-9";

/// The storefront application with administrators able to sign in next to customers.
pub fn configure() -> ApplicationBuilder {
    with_customers(super::storefront::configure())
}

/// `builder` with administrators able to sign in next to customers.
pub fn with_customers(builder: ApplicationBuilder) -> ApplicationBuilder {
    builder
        .with_views(|views, _| {
            views.namespace("gp247_test", "tests/views");
        })
        .with_auth(|auth, config| {
            admin_auth(auth, config);
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(laravel::inertia::middleware(super::admin::TestInertia));
            });
        })
}

/// Creates the application of [`configure`].
pub fn create() -> Application {
    configure().create()
}

/// A shop open for customers: its texts, currencies and messages on.
pub async fn customers_ready() {
    gp247_core::testing::assert_test_database().await;
    seed_languages().await.expect("seed core texts");
    shop_ready().await;
    seed_storefront().await.expect("seed storefront texts");
    gp247_shop::shop_admin::infrastructure::seed::seed_shop_admin()
        .await
        .expect("seed shop admin texts and settings");
    gp247_shop::shop_address::infrastructure::seed::seed_shop_address()
        .await
        .expect("seed address texts");
    setting("email_action_mode", "1").await;
}

/// Adds an active customer of the root store signing in with `email` and [`PASSWORD`]; returns the id.
pub async fn customer(email: &str) -> String {
    customer_of(StoreId::root().as_str(), email).await
}

/// Adds an active customer of `store`.
pub async fn customer_of(store: &str, email: &str) -> String {
    let id = String::from(UlidIdGenerator.next("CUS").expect("customer id"));
    let address = String::from(UlidIdGenerator.next("CAD").expect("address id"));
    let hash = laravel::hash::make(PASSWORD).await.expect("hash").into_string();
    db::query!(
        "INSERT INTO gp247_shop_customer (id, first_name, last_name, email, password, address_id, address1, country, status, store_id, created_at, updated_at)
         VALUES ({id}, 'Ana', 'Lee', {email}, {hash}, {address}, '1 Main St', 'US', 1, {store}, now(), now())"
    )
    .insert()
    .await
    .expect("customer");
    db::query!(
        "INSERT INTO gp247_shop_customer_address (id, customer_id, first_name, last_name, address1, country, created_at, updated_at)
         VALUES ({address}, {id}, 'Ana', 'Lee', '1 Main St', 'US', now(), now())"
    )
    .insert()
    .await
    .expect("address");
    id
}

/// Locks customer `id`.
pub async fn lock(id: &str) {
    db::query!("UPDATE gp247_shop_customer SET status = 0 WHERE id = {id}")
        .update()
        .await
        .expect("lock customer");
}

/// Signs in with `email` and `password` through the form.
pub async fn sign_in(app: &Application, email: &str, password: &str) -> TestResponse {
    app.post("/customer/login")
        .form([("email", email), ("password", password)])
        .await
}

/// Signs in with `email` and [`PASSWORD`], which must work; the answer carries the browser's cookies.
pub async fn signed_in(app: &Application, email: &str) -> TestResponse {
    let response = sign_in(app, email, PASSWORD).await;
    response.assert_status(303).assert_session_present("_auth.customer.id");
    response
}

/// Whether the browser holding the cookies of `visit` may open the account.
pub async fn is_signed_in(app: &Application, visit: &TestResponse) -> bool {
    app.get("/customer").with_cookies_from(visit).await.status() == 200
}

/// The last message sent about `kind` to `email`.
pub fn letter_link(
    mail: &laravel::mail::MailFake,
    kind: gp247_shop::storefront::application::mail::AccountMailKind,
) -> Option<String> {
    mail.sent::<gp247_shop::storefront::application::mail::AccountMail>()
        .into_iter()
        .rev()
        .find(|sent| sent.mailable().kind == kind)
        .map(|sent| sent.mailable().url.clone())
}

/// Path and query of a link.
pub fn path_of(url: &str) -> String {
    let start = url.find("://").map_or(0, |at| at + 3);
    url[start..]
        .find('/')
        .map_or_else(|| "/".to_string(), |at| url[start + at..].to_string())
}
