//! Feature-Test: a new password, however it was set, signs the customer out of every other browser and application; a
//! forgotten one is replaced through a link that works once and says nothing about who has an account.
// @aidlc-unit storefront
// @aidlc-story US-LW-password-change-revokes-api-sessions
// @aidlc-story US-CMP-mail-link-configured-domain
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-adr ADR-storefront-customer-credentials
// @aidlc-adr ADR-storefront-customer-mail

mod support;

use gp247_shop::storefront::application::mail::{AccountMail, AccountMailKind};
use laravel::db;
use laravel::mail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;
use support::customer::{
    PASSWORD, customer, customer_of, customers_ready, is_signed_in, letter_link, lock, sign_in, signed_in,
};
use support::storefront::{VENDOR, VENDOR_DOMAIN, setting, vendor_store};

const NEW_PASSWORD: &str = "Another-horse-7";

/// Opens an application session of customer `id`, as the API does.
async fn api_session(id: &str) {
    let session = laravel::str::ulid().to_string();
    db::query!(
        "INSERT INTO gp247_api_session (id, tokenable_type, tokenable_id, audience, created_at, updated_at)
         VALUES ({session}, 'customer', {id}, 'customer', now(), now())"
    )
    .insert()
    .await
    .unwrap();
}

/// How many application sessions of customer `id` still work.
async fn open_api_sessions(id: &str) -> i64 {
    db::query!("SELECT COUNT(*) FROM gp247_api_session WHERE tokenable_id = {id} AND revoked_at IS NULL")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap_or(0)
}

/// Sends the form of the reset page.
async fn reset(app: &Application, token: &str, email: &str, password: &str) -> TestResponse {
    app.post("/customer/password/reset")
        .form([
            ("token", token),
            ("email", email),
            ("password", password),
            ("password_confirmation", password),
        ])
        .await
}

/// Asks for a link for `email` and returns the key it carries, if a message was sent.
async fn token_for(app: &Application, email: &str) -> Option<String> {
    let mail = mail::fake();
    app.post("/customer/password/email")
        .form([("email", email)])
        .await
        .assert_status(303);
    letter_link(&mail, AccountMailKind::Reset).and_then(|url| url.rsplit('/').next().map(str::to_string))
}

/// Changing the password needs the current one; this browser stays, every other browser and application is out.
#[laravel::test(app = support::customer::create)]
async fn changing_the_password_signs_everything_else_out(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let here = signed_in(&app, "ana@example.com").await;
    let elsewhere = signed_in(&app, "ana@example.com").await;
    api_session(&id).await;
    api_session(&id).await;
    let form = |current: &str, password: &str, again: &str| {
        [
            ("current_password", current.to_string()),
            ("password", password.to_string()),
            ("password_confirmation", again.to_string()),
        ]
    };

    for (current, password, again, field) in [
        ("wrong-password", NEW_PASSWORD, NEW_PASSWORD, "current_password"),
        (PASSWORD, "", "", "password"),
        (PASSWORD, NEW_PASSWORD, "other", "password_confirmation"),
    ] {
        app.post("/customer/change_password")
            .with_cookies_from(&here)
            .form(form(current, password, again))
            .await
            .assert_status(303)
            .assert_session_present(&format!("gp247_storefront_form.errors.{field}"));
        app.get("/customer/change-password")
            .with_cookies_from(&here)
            .await
            .assert_see(&format!(r#"data-testid="storefront-password-{field}-error""#));
    }
    assert_eq!(open_api_sessions(&id).await, 2, "a refused change signs nobody out");
    assert!(is_signed_in(&app, &elsewhere).await);

    let done = app
        .post("/customer/change_password")
        .with_cookies_from(&here)
        .form(form(PASSWORD, NEW_PASSWORD, NEW_PASSWORD))
        .await;

    done.assert_status(303).assert_session_missing("gp247_storefront_form");
    assert!(is_signed_in(&app, &done).await, "the browser that changed it stays");
    assert!(!is_signed_in(&app, &elsewhere).await);
    assert_eq!(open_api_sessions(&id).await, 0);
    sign_in(&app, "ana@example.com", NEW_PASSWORD)
        .await
        .assert_session_present("_auth.customer.id");
}

/// An administrator setting a password has the same effect; changing anything else signs nobody out.
#[laravel::test(app = support::customer::create)]
async fn an_administrator_setting_a_password_signs_the_customer_out(app: Application) {
    customers_ready().await;
    let owner = support::admin::owner().await;
    let id = customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;
    api_session(&id).await;
    let edit = format!("/gp247_admin/customer/edit/{id}");
    let form = |password: &str| {
        json!({
            "first_name": "Anna", "last_name": "Lee", "email": "ana@example.com", "phone": "0901234567", "status": "1",
            "address": { "address1": "1 Main St", "country": "US" },
            "password": password, "password_confirmation": password,
        })
    };

    app.post(&edit).acting_as(&owner).json(form("")).await.assert_redirect();
    assert_eq!(open_api_sessions(&id).await, 1);
    assert!(is_signed_in(&app, &visit).await);

    app.post(&edit)
        .acting_as(&owner)
        .json(form(NEW_PASSWORD))
        .await
        .assert_redirect();
    assert_eq!(open_api_sessions(&id).await, 0);
    assert!(!is_signed_in(&app, &visit).await);
}

/// The answer to "forgotten password" is the same for a known and an unknown address; only the known one gets a link,
/// to the store the customer belongs to whatever domain the request came through.
#[laravel::test(app = support::customer::create)]
async fn asking_for_a_link_never_tells_who_has_an_account(app: Application) {
    customers_ready().await;
    vendor_store().await;
    customer_of(VENDOR, "ana@example.com").await;
    let mail = mail::fake();

    let known = app
        .post("/customer/password/email")
        .form([("email", "ana@example.com")])
        .await;
    let unknown = app
        .post("/customer/password/email")
        .form([("email", "nobody@example.com")])
        .await;

    assert_eq!(known.status(), unknown.status());
    assert_eq!(known.header("location"), unknown.header("location"));
    assert_eq!(
        known.session("gp247_storefront_flash"),
        unknown.session("gp247_storefront_flash")
    );
    let link = letter_link(&mail, AccountMailKind::Reset).expect("one message");
    assert!(
        link.contains(&format!("//{VENDOR_DOMAIN}/customer/password/reset/")),
        "{link}"
    );
    assert_eq!(mail.sent::<AccountMail>().len(), 1);
    let stored = db::query!("SELECT token FROM gp247_shop_password_resets WHERE email = 'ana@example.com'")
        .scalar::<String>()
        .await
        .unwrap()
        .unwrap();
    assert!(!link.contains(&stored), "only a digest of the key is stored");
}

/// The link replaces the password once, signs the customer in and everything else out; it is of no use a second time
/// or for another address.
#[laravel::test(app = support::customer::create)]
async fn a_link_replaces_the_password_once(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    customer("bob@example.com").await;
    let elsewhere = signed_in(&app, "ana@example.com").await;
    api_session(&id).await;
    let token = token_for(&app, "ana@example.com").await.expect("a link");

    app.get(format!("/customer/password/reset/{token}"))
        .await
        .assert_ok()
        .assert_header("referrer-policy", "no-referrer")
        .assert_see(&format!(r#"name="token" value="{token}""#));
    reset(&app, &token, "bob@example.com", NEW_PASSWORD)
        .await
        .assert_session_present("gp247_storefront_form.errors.email");
    reset(&app, &token, "ana@example.com", "short")
        .await
        .assert_session_present("gp247_storefront_form.errors.password");

    let done = reset(&app, &token, "ana@example.com", NEW_PASSWORD).await;
    done.assert_status(303).assert_session_present("_auth.customer.id");
    assert!(is_signed_in(&app, &done).await);
    assert!(!is_signed_in(&app, &elsewhere).await);
    assert_eq!(open_api_sessions(&id).await, 0);

    reset(&app, &token, "ana@example.com", "Third-horse-55")
        .await
        .assert_session_missing("_auth.customer")
        .assert_session_present("gp247_storefront_form.errors.email");
}

/// An hour-old link no longer works, and a new one cannot be asked for within a minute.
#[laravel::test(app = support::customer::create)]
async fn an_old_link_no_longer_works(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let token = token_for(&app, "ana@example.com").await.expect("a link");
    assert_eq!(token_for(&app, "ana@example.com").await, None, "one link a minute");
    db::query!("UPDATE gp247_shop_password_resets SET created_at = created_at - interval '61 minutes'")
        .update()
        .await
        .unwrap();

    reset(&app, &token, "ana@example.com", NEW_PASSWORD)
        .await
        .assert_session_present("gp247_storefront_form.errors.email");
    let fresh = token_for(&app, "ana@example.com").await.expect("another link");
    assert_ne!(fresh, token);
}

/// A locked customer may replace the password but stays locked.
#[laravel::test(app = support::customer::create)]
async fn a_locked_customer_is_not_signed_in_by_a_new_password(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let token = token_for(&app, "ana@example.com").await.expect("a link");
    lock(&id).await;

    let done = reset(&app, &token, "ana@example.com", NEW_PASSWORD).await;

    done.assert_status(303)
        .assert_header_contains("location", "/customer/login")
        .assert_session_missing("_auth.customer");
    sign_in(&app, "ana@example.com", NEW_PASSWORD)
        .await
        .assert_session_missing("_auth.customer");
}

/// A store that sends no messages says so instead of promising a link.
#[laravel::test(app = support::customer::create)]
async fn a_store_without_messages_says_so(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    setting("email_action_mode", "0").await;

    app.get("/customer/forgot")
        .await
        .assert_ok()
        .assert_see(r#"data-testid="storefront-forgot-mail-off""#);
    assert_eq!(token_for(&app, "ana@example.com").await, None);
}

/// A link asked for before the customer chose a new password cannot undo it.
#[laravel::test(app = support::customer::create)]
async fn a_new_password_ends_the_links_asked_for_before(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let token = token_for(&app, "ana@example.com").await.expect("a link");
    let visit = signed_in(&app, "ana@example.com").await;
    app.post("/customer/change_password")
        .with_cookies_from(&visit)
        .form([
            ("current_password", PASSWORD),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_session_missing("gp247_storefront_form");

    reset(&app, &token, "ana@example.com", "Third-horse-55")
        .await
        .assert_session_present("gp247_storefront_form.errors.email");
    sign_in(&app, "ana@example.com", NEW_PASSWORD)
        .await
        .assert_session_present("_auth.customer.id");
}

/// Somebody at an open browser cannot try passwords for ever, and their tries do not lock the owner out of signing in.
#[laravel::test(app = support::customer::create)]
async fn guessing_the_current_password_has_to_wait(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let guess = |host: u8, current: &'static str| {
        app.post("/customer/change_password")
            .with_cookies_from(&visit)
            .with_ip([198, 51, 100, host])
            .form([
                ("current_password", current),
                ("password", NEW_PASSWORD),
                ("password_confirmation", NEW_PASSWORD),
            ])
    };
    for host in 1..=6 {
        for _ in 0..5 {
            guess(host, "wrong-password").await.assert_status(303);
        }
    }

    let refused = guess(7, PASSWORD).await;

    let errors = refused
        .session("gp247_storefront_form.errors.current_password")
        .map(|errors| errors.to_string())
        .unwrap_or_default();
    assert!(errors.contains("Too many attempts"), "{errors}");
    sign_in(&app, "ana@example.com", PASSWORD)
        .await
        .assert_session_present("_auth.customer.id");
}

/// One address gets a few links an hour at most, whoever asks; the answer stays the same.
#[laravel::test(app = support::customer::create)]
async fn one_address_gets_a_few_links_an_hour(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let mut sent = 0;
    for _ in 0..7 {
        db::query!("UPDATE gp247_shop_password_resets SET created_at = created_at - interval '2 minutes'")
            .update()
            .await
            .unwrap();
        app.travel(61.seconds());
        sent += usize::from(token_for(&app, "ana@example.com").await.is_some());
    }
    assert_eq!(sent, 5);
}
