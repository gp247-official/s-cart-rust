//! Feature-Test: a store may ask customers to confirm their address. The link works in any browser without signing in,
//! for an hour and for the address it was sent to; until then the shop stays open but the account does not.
// @aidlc-unit storefront
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-story US-CMP-mail-link-configured-domain
// @aidlc-adr ADR-storefront-customer-credentials

mod support;

use gp247_core::kernel::Locale;
use gp247_shop::storefront::application::mail::{AccountMail, AccountMailKind};
use gp247_shop::storefront::infrastructure::customer_jobs::SendVerificationLink;
use laravel::db;
use laravel::mail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;
use support::customer::{customer, customer_of, customers_ready, is_signed_in, letter_link, path_of, signed_in};
use support::storefront::{ROOT, VENDOR, VENDOR_DOMAIN, product, setting, vendor_store};

/// A store asking for confirmation and a signed-in customer who has not confirmed; returns the id and the browser.
async fn unconfirmed(app: &Application) -> (String, TestResponse) {
    customers_ready().await;
    setting("customer_verify", "1").await;
    let id = customer("ana@example.com").await;
    let visit = signed_in(app, "ana@example.com").await;
    (id, visit)
}

/// Asks for the confirmation link from the account and returns its path.
async fn link(app: &Application, visit: &TestResponse) -> String {
    let mail = mail::fake();
    app.post("/customer/email/verify")
        .with_cookies_from(visit)
        .await
        .assert_status(303);
    path_of(&letter_link(&mail, AccountMailKind::Verify).expect("a link"))
}

/// Whether customer `id` confirmed their address.
async fn confirmed(id: &str) -> bool {
    db::query!("SELECT email_verified_at IS NOT NULL FROM gp247_shop_customer WHERE id = {id}")
        .scalar::<bool>()
        .await
        .unwrap()
        .unwrap_or(false)
}

/// Until the address is confirmed the customer browses and fills the cart, but the account asks for it.
#[laravel::test(app = support::customer::create)]
async fn an_unconfirmed_customer_may_shop_but_not_use_the_account(app: Application) {
    let (_, visit) = unconfirmed(&app).await;
    let mug = product(ROOT, "mug", "Mug", "5").await;

    app.get("/product/mug").with_cookies_from(&visit).await.assert_ok();
    app.post("/cart_add")
        .with_cookies_from(&visit)
        .form([("product_id", mug.as_str())])
        .await
        .assert_status(303);
    for page in ["/customer", "/customer/address-list", "/customer/change-password"] {
        app.get(page)
            .with_cookies_from(&visit)
            .await
            .assert_status(303)
            .assert_header_contains("location", "/customer/email/verify");
    }
    app.get("/customer/email/verify")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see("ana@example.com")
        .assert_see(r#"data-testid="storefront-verify-resend""#);
}

/// The link confirms the address in a browser that is not signed in, signs nobody in, and may be opened again.
#[laravel::test(app = support::customer::create)]
async fn the_link_works_in_any_browser_and_twice(app: Application) {
    let (id, visit) = unconfirmed(&app).await;
    let link = link(&app, &visit).await;

    let opened = app.get(&link).await;
    opened.assert_status(303).assert_session_missing("_auth.customer");
    assert!(confirmed(&id).await);
    app.get(&link).await.assert_status(303);
    assert!(is_signed_in(&app, &visit).await, "the account opens now");
    app.get("/customer/email/verify")
        .with_cookies_from(&visit)
        .await
        .assert_status(303);
}

/// A changed or old link is refused.
#[laravel::test(app = support::customer::create)]
async fn a_changed_or_old_link_is_refused(app: Application) {
    let (id, visit) = unconfirmed(&app).await;
    let link = link(&app, &visit).await;

    app.get(format!("{link}0")).await.assert_status(401);
    app.get(link.replace(&id, "CUS-other")).await.assert_status(401);
    app.get(link.split('?').next().unwrap_or_default())
        .await
        .assert_status(401);
    app.travel(61.minutes());
    app.get(&link).await.assert_status(401);
    assert!(!confirmed(&id).await);
}

/// A link sent to the address before is of no use after the address changed, nor to another signed-in customer.
#[laravel::test(app = support::customer::create)]
async fn a_link_is_only_for_its_own_address_and_customer(app: Application) {
    let (id, visit) = unconfirmed(&app).await;
    let link = link(&app, &visit).await;
    customer("bob@example.com").await;
    let bob = signed_in(&app, "bob@example.com").await;

    app.get(&link).with_cookies_from(&bob).await.assert_status(303);
    assert!(!confirmed(&id).await);
    db::query!("UPDATE gp247_shop_customer SET email = 'ana@new.example.com' WHERE id = {id}")
        .update()
        .await
        .unwrap();
    app.get(&link).await.assert_status(303);
    assert!(!confirmed(&id).await);
}

/// A store that sends no messages cannot ask for a confirmation nobody could give.
#[laravel::test(app = support::customer::create)]
async fn nobody_is_held_back_when_the_store_sends_no_messages(app: Application) {
    let (_, visit) = unconfirmed(&app).await;
    assert!(!is_signed_in(&app, &visit).await);

    setting("email_action_mode", "0").await;

    assert!(is_signed_in(&app, &visit).await);
}

/// Asking again and again sends one message a minute: the address may be somebody else's.
#[laravel::test(app = support::customer::create)]
async fn asking_again_at_once_sends_nothing_more(app: Application) {
    let (_, visit) = unconfirmed(&app).await;
    let mail = mail::fake();
    for _ in 0..3 {
        app.post("/customer/email/verify")
            .with_cookies_from(&visit)
            .await
            .assert_status(303);
    }
    assert_eq!(mail.sent::<AccountMail>().len(), 1);
}

/// An address an administrator changes has to be confirmed again; changing anything else keeps the confirmation.
#[laravel::test(app = support::customer::create)]
async fn a_changed_address_has_to_be_confirmed_again(app: Application) {
    let (id, visit) = unconfirmed(&app).await;
    let link = link(&app, &visit).await;
    app.get(&link).await.assert_status(303);
    let owner = support::admin::owner().await;
    let form = |email: &str| {
        json!({
            "first_name": "Anna", "last_name": "Lee", "email": email, "status": "1",
            "address": { "address1": "1 Main St", "country": "US" },
        })
    };
    let edit = format!("/gp247_admin/customer/edit/{id}");

    app.post(&edit)
        .acting_as(&owner)
        .json(form("ana@example.com"))
        .await
        .assert_redirect();
    assert!(confirmed(&id).await);

    app.post(&edit)
        .acting_as(&owner)
        .json(form("ana@new.example.com"))
        .await
        .assert_redirect();
    assert!(!confirmed(&id).await);
}

/// The link leads to the domain of the customer's own store, whatever address the request came through: whoever controls
/// another one must not get the key.
#[laravel::test(app = support::customer::create)]
async fn the_link_leads_to_the_store_of_the_customer(_app: Application) {
    customers_ready().await;
    vendor_store().await;
    setting("customer_verify", "1").await;
    let id = customer_of(VENDOR, "ana@example.com").await;
    let mail = mail::fake();
    SendVerificationLink {
        customer_id: id,
        locale: Locale::parse("en").expect("locale"),
    }
    .dispatch()
    .await
    .expect("sent");
    let link = letter_link(&mail, AccountMailKind::Verify).expect("a link");
    assert!(
        link.contains(&format!("//{VENDOR_DOMAIN}/customer/email/verify/")),
        "{link}"
    );
}
