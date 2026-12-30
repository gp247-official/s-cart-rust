//! Feature-Test: a visitor registers on the storefront. The form follows the customer settings of the store, the new
//! customer belongs to the store of that domain, and nothing only a shopkeeper decides can be posted along.
// @aidlc-unit storefront
// @aidlc-story US-LW-checkout-city-district
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-adr ADR-storefront-customer-credentials
// @aidlc-adr ADR-storefront-customer-mail
// @aidlc-story US-CMP-queued-mail-store-context

mod support;

use gp247_core::compat_foundation::application::outbound::MailStore;
use gp247_core::kernel::StoreId;
use gp247_shop::storefront::application::mail::{AccountMail, AccountMailKind};
use laravel::db;
use laravel::mail;
use laravel::testing::prelude::*;
use support::customer::{PASSWORD, customer, customers_ready, letter_link, signed_in};
use support::storefront::{ROOT, VENDOR, VENDOR_DOMAIN, product, setting, vendor_store};

/// What the tests read of a customer.
#[derive(Debug, db::FromRow)]
struct Registered {
    id: String,
    password: Option<String>,
    status: i16,
    store_id: String,
    address_id: String,
    district: Option<String>,
    verified: bool,
}

/// The customer registered as `email`.
async fn registered(email: &str) -> Option<Registered> {
    db::query!(
        "SELECT id, password, status, store_id, address_id, district, email_verified_at IS NOT NULL AS verified
         FROM gp247_shop_customer WHERE email = {email}"
    )
    .select_one_as()
    .await
    .unwrap()
}

/// The least a visitor fills in.
fn form(email: &str) -> Vec<(&'static str, String)> {
    vec![
        ("first_name", "Ana".into()),
        ("last_name", "Lee".into()),
        ("email", email.into()),
        ("phone", "0901234567".into()),
        ("address1", "1 Main St".into()),
        ("country", "US".into()),
        ("password", PASSWORD.into()),
        ("password_confirmation", PASSWORD.into()),
    ]
}

/// Registering creates an active customer with a default address, signs them in with the cart they had, and welcomes
/// them when the store says so.
#[laravel::test(app = support::customer::create)]
async fn a_visitor_registers_and_is_signed_in_with_their_cart(app: Application) {
    customers_ready().await;
    setting("welcome_customer", "1").await;
    let mail = mail::fake();
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let guest = app
        .post("/cart_add")
        .form([("product_id", mug.as_str()), ("qty", "2")])
        .await;

    let done = app
        .post("/customer/register")
        .with_cookies_from(&guest)
        .form(form("ana@example.com"))
        .await;

    done.assert_status(303)
        .assert_header_contains("location", "/customer")
        .assert_session_present("_auth.customer.id");
    let ana = registered("ana@example.com").await.expect("registered");
    assert_eq!((ana.status, ana.store_id.as_str()), (1, ROOT));
    assert!(ana.id.starts_with("CUS-") && ana.address_id.starts_with("CAD-"));
    assert!(ana.password.is_some_and(|hash| hash.starts_with("$2")));
    app.get("/cart")
        .with_cookies_from(&done)
        .await
        .assert_see(r#"data-testid="storefront-cart-total">$10.00"#);
    let id = ana.id.as_str();
    let kept = db::query!("SELECT content FROM gp247_shop_shoppingcart WHERE identifier = {id}")
        .scalar::<String>()
        .await
        .unwrap();
    assert!(
        kept.is_some_and(|cart| cart.contains(&mug)),
        "the cart is saved for the next visit"
    );
    assert!(letter_link(&mail, AccountMailKind::Welcome).is_some_and(|url| url.ends_with("/customer")));
}

/// An e-mail address is required on the web even where an administrator may leave it blank; one already used is refused
/// whatever its case, and what was typed comes back without the password.
#[laravel::test(app = support::customer::create)]
async fn a_missing_or_used_email_is_refused_and_the_form_comes_back(app: Application) {
    customers_ready().await;
    setting("customer_phone", "1").await;
    customer("ana@example.com").await;

    for email in ["", "not-an-address", "ANA@Example.com"] {
        let refused = app.post("/customer/register").form(form(email)).await;
        refused
            .assert_status(303)
            .assert_session_missing("_auth.customer")
            .assert_session_present("gp247_storefront_form.errors.email")
            .assert_session_missing("gp247_storefront_form.old.password")
            .assert_session_missing("gp247_storefront_form.old.password_confirmation");
        let page = app.get("/customer/register").with_cookies_from(&refused).await;
        page.assert_ok()
            .assert_see(r#"data-testid="storefront-register-email-error""#)
            .assert_see("value=\"0901234567\"");
        assert!(!page.text().contains(PASSWORD));
    }
}

/// A short password, or one typed differently the second time, is refused.
#[laravel::test(app = support::customer::create)]
async fn a_weak_or_mistyped_password_is_refused(app: Application) {
    customers_ready().await;
    for (password, again, field) in [
        ("", "", "password"),
        ("short", "short", "password"),
        (PASSWORD, "Correct-horse-8", "password_confirmation"),
    ] {
        let mut fields = form("ana@example.com");
        fields.retain(|(name, _)| !name.starts_with("password"));
        fields.push(("password", password.into()));
        fields.push(("password_confirmation", again.into()));
        let refused = app.post("/customer/register").form(fields).await;
        refused.assert_session_present(&format!("gp247_storefront_form.errors.{field}"));
    }
    assert!(registered("ana@example.com").await.is_none());
}

/// Group, status, store, id and confirmation are never taken from the form.
#[laravel::test(app = support::customer::create)]
async fn a_visitor_cannot_choose_what_the_shopkeeper_decides(app: Application) {
    customers_ready().await;
    vendor_store().await;
    let mut fields = form("ana@example.com");
    fields.extend([
        ("id", "CUS-mine".to_string()),
        ("group", "9".to_string()),
        ("status", "0".to_string()),
        ("store_id", VENDOR.to_string()),
        ("email_verified_at", "2020-01-01 00:00:00".to_string()),
    ]);

    app.post("/customer/register").form(fields).await.assert_status(303);

    let ana = registered("ana@example.com").await.expect("registered");
    assert_ne!(ana.id, "CUS-mine");
    assert_eq!((ana.status, ana.store_id.as_str()), (1, ROOT));
    assert!(!ana.verified);
    let id = ana.id.as_str();
    let chosen = db::query!("SELECT COUNT(*) FROM gp247_shop_customer WHERE id = {id} AND \"group\" = 9")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(chosen, Some(0));
}

/// A customer registering on a vendor's domain belongs to that store and can sign in on every store of the site.
#[laravel::test(app = support::customer::create)]
async fn a_new_customer_belongs_to_the_store_of_the_domain(app: Application) {
    customers_ready().await;
    vendor_store().await;

    app.post(format!("http://{VENDOR_DOMAIN}/customer/register"))
        .form(form("ana@example.com"))
        .await
        .assert_status(303);

    let ana = registered("ana@example.com").await.expect("registered");
    assert_eq!(ana.store_id, VENDOR);
    let visit = signed_in(&app, "ana@example.com").await;
    app.get("/customer/change-infomation")
        .with_cookies_from(&visit)
        .await
        .assert_ok();
}

/// The messages to a customer of a vendor's store name that store, so they go over its SMTP account.
#[laravel::test(app = support::customer::create)]
async fn the_messages_to_a_customer_of_a_vendor_name_its_store(app: Application) {
    customers_ready().await;
    vendor_store().await;
    for key in ["email_action_mode", "welcome_customer"] {
        db::query!("INSERT INTO gp247_admin_config (code, key, value, security, store_id) VALUES ('email_action', {key}, '1', 0, {VENDOR})")
            .insert()
            .await
            .expect("vendor setting");
    }
    laravel::resolve::<gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository>()
        .await
        .expect("config repository")
        .invalidate(&StoreId::parse(VENDOR).expect("vendor id"))
        .await
        .expect("invalidate");
    let mail = mail::fake();

    app.post(format!("http://{VENDOR_DOMAIN}/customer/register"))
        .form(form("ana@example.com"))
        .await
        .assert_status(303);

    let sent = mail.sent::<AccountMail>();
    assert!(!sent.is_empty(), "the customer gets a message");
    for letter in &sent {
        let store = letter.option::<MailStore>().expect("option").expect("store attached");
        assert_eq!(
            store.store().expect("store id"),
            StoreId::parse(VENDOR).expect("vendor id")
        );
    }
}

/// The district shows and is required when the store says so, and is not asked otherwise.
#[laravel::test(app = support::customer::create)]
async fn the_address_fields_follow_the_store_settings(app: Application) {
    customers_ready().await;
    setting("customer_district", "0").await;
    app.get("/customer/register")
        .await
        .assert_ok()
        .assert_dont_see(r#"name="district""#);

    setting("customer_district", "1").await;
    setting("customer_district_required", "1").await;
    app.get("/customer/register").await.assert_see(r#"name="district""#);
    let refused = app.post("/customer/register").form(form("ana@example.com")).await;
    refused.assert_session_present("gp247_storefront_form.errors");
    assert!(registered("ana@example.com").await.is_none());
    app.get("/customer/register")
        .with_cookies_from(&refused)
        .await
        .assert_see(r#"data-testid="storefront-register-address-district-error""#);

    let mut fields = form("ana@example.com");
    fields.push(("district", "Ba Dinh".into()));
    app.post("/customer/register").form(fields).await.assert_status(303);
    assert_eq!(
        registered("ana@example.com")
            .await
            .and_then(|ana| ana.district)
            .as_deref(),
        Some("Ba Dinh")
    );
}

/// One client may register only a few times a minute.
#[laravel::test(app = support::customer::create)]
async fn registering_again_and_again_has_to_wait(app: Application) {
    customers_ready().await;
    for _ in 0..5 {
        app.post("/customer/register").form(form("")).await.assert_status(303);
    }
    app.post("/customer/register").form(form("")).await.assert_status(429);
}

/// A form filled in half never tells that an address has an account: looking for addresses would leave no trace.
#[laravel::test(app = support::customer::create)]
async fn a_half_filled_form_does_not_tell_who_has_an_account(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let mut answers = Vec::new();
    for email in ["ana@example.com", "nobody@example.com"] {
        let mut fields = form(email);
        fields.retain(|(name, _)| !name.starts_with("password"));
        let refused = app.post("/customer/register").form(fields).await;
        refused
            .assert_session_present("gp247_storefront_form.errors.password")
            .assert_session_missing("gp247_storefront_form.errors.email");
        answers.push(
            refused
                .session("gp247_storefront_form.errors")
                .map(|errors| errors.to_string()),
        );
    }
    assert_eq!(answers[0], answers[1]);
}
