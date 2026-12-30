//! Feature-Test: every sign-in and account page is drawn by the base screens with what the data map promises, in the
//! customer's language, reachable by keyboard-only and script-less browsers, and never kept by a shared cache.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-adr ADR-storefront-customer-session-guard

mod support;

use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use gp247_front::frontend_template_dev::testing::sample_context;
use laravel::db;
use laravel::testing::prelude::*;
use support::customer::{customer, customers_ready, signed_in};
use support::storefront::setting;

/// Names of the variables the data map lists for `screen`.
fn promised(screen: ScreenId) -> Vec<String> {
    let sample = sample_context(screen);
    sample
        .as_object()
        .map(|variables| variables.keys().cloned().collect())
        .unwrap_or_default()
}

/// The first text key printed instead of its text, if any.
fn untranslated(html: &str) -> Option<String> {
    let at = html.find("customer.")?;
    Some(html[at..].chars().take(60).collect())
}

/// The pages of a visitor: each is drawn, has one heading and a form that posts without scripts, and is not stored.
#[laravel::test(app = support::customer::create)]
async fn the_visitor_pages_are_drawn_and_never_stored(app: Application) {
    customers_ready().await;
    for (path, heading, form) in [
        ("/customer/login", "storefront-login", "/customer/login"),
        ("/customer/register", "storefront-register", "/customer/register"),
        ("/customer/forgot", "storefront-forgot", "/customer/password/email"),
        (
            "/customer/password/reset/some-key",
            "storefront-reset",
            "/customer/password/reset",
        ),
    ] {
        let page = app.get(path).await;
        page.assert_ok()
            .assert_header("cache-control", "no-store, private")
            .assert_see(&format!(r#"data-testid="{heading}""#))
            .assert_see(&format!(r#"action="http://localhost{form}""#))
            .assert_see("noindex");
        let html = page.text();
        assert_eq!(html.matches("<h1").count(), 1, "{path}");
        assert!(html.contains(r#"name="_token""#), "{path}");
        assert_eq!(untranslated(&html), None, "{path} shows an untranslated text");
    }
}

/// The pages of a customer: each is drawn with the account menu and marks the visitor as signed in.
#[laravel::test(app = support::customer::create)]
async fn the_account_pages_are_drawn_for_the_customer(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;
    for (path, area) in [
        ("/customer", "storefront-account"),
        ("/customer/change-infomation", "storefront-profile"),
        ("/customer/change-password", "storefront-password"),
        ("/customer/address-list", "storefront-addresses"),
        ("/customer/add-address", "storefront-address-form"),
    ] {
        let page = app.get(path).with_cookies_from(&visit).await;
        page.assert_ok()
            .assert_header("cache-control", "no-store, private")
            .assert_see(&format!(r#"data-testid="{area}""#))
            .assert_see(r#"data-testid="storefront-account-nav-logout""#)
            .assert_see(r#"data-testid="storefront-visitor-account""#);
        assert_eq!(untranslated(&page.text()), None, "{path} shows an untranslated text");
    }
}

/// The data map names everything the pages above print.
#[test]
fn the_data_map_lists_what_the_account_templates_read() {
    for (screen, names) in [
        (ScreenId::Login, vec!["auth_urls", "form"]),
        (
            ScreenId::Register,
            vec!["auth_urls", "fields", "address_block", "customFields"],
        ),
        (ScreenId::Forgot, vec!["auth_urls", "mail_is_on"]),
        (ScreenId::Reset, vec!["auth_urls", "token"]),
        (ScreenId::Verify, vec!["auth_urls", "customer"]),
        (ScreenId::AccountIndex, vec!["account_urls", "customer"]),
        (
            ScreenId::ChangeInformation,
            vec!["account_urls", "fields", "address_block", "customFields"],
        ),
        (ScreenId::ChangePassword, vec!["account_urls"]),
        (ScreenId::AddressList, vec!["account_urls", "addresses", "address_form"]),
    ] {
        let promised = promised(screen);
        for name in names {
            assert!(promised.iter().any(|known| known == name), "{screen}: {name}");
        }
    }
}

/// The pages speak the language of the store.
#[laravel::test(app = support::customer::create)]
async fn the_pages_speak_the_language_of_the_store(app: Application) {
    customers_ready().await;
    db::query!(
        "INSERT INTO gp247_admin_language (name, code, status, sort)
         SELECT 'Tiếng Việt', 'vi', 1, 1 WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language WHERE code = 'vi')"
    )
    .insert()
    .await
    .unwrap();
    db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code = 'vi'")
        .update()
        .await
        .unwrap();
    db::query!("UPDATE gp247_admin_store SET language = 'vi' WHERE id = '1'")
        .update()
        .await
        .unwrap();

    app.get("/customer/login").await.assert_ok().assert_see("Đăng nhập");
    app.post("/customer/login")
        .form([("email", "nobody@example.com"), ("password", "wrong-password")])
        .await
        .assert_session_where("gp247_storefront_form.errors.email", |errors: Vec<String>| {
            errors == ["Email hoặc mật khẩu không đúng."]
        });
}

/// A shop that is told to show no phone number shows none, and shows it when told to.
#[laravel::test(app = support::customer::create)]
async fn the_profile_shows_the_fields_the_store_chose(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let page = app.get("/customer/change-infomation").with_cookies_from(&visit).await;
    page.assert_dont_see(r#"name="phone""#);

    setting("customer_phone", "1").await;

    let page = app.get("/customer/change-infomation").with_cookies_from(&visit).await;
    page.assert_see(r#"name="phone""#);
}

/// No page that names the customer may be kept for the next person at the browser; a guest's pages are left as they are.
#[laravel::test(app = support::customer::create)]
async fn pages_naming_the_customer_are_never_stored(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;
    for path in ["/", "/product", "/cart"] {
        app.get(path)
            .with_cookies_from(&visit)
            .await
            .assert_ok()
            .assert_header("cache-control", "no-store, private");
    }
}

/// The application with the language in storefront addresses.
fn with_language_in_addresses() -> Application {
    support::customer::configure()
        .with_env("GP247_SEO_LANG", "true")
        .create()
}

/// With the language in the address, forms, answers and mailed links stay in the language of the page.
#[laravel::test(app = with_language_in_addresses)]
async fn forms_and_links_keep_the_language_of_the_page(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code IN ('en', 'vi')")
        .update()
        .await
        .unwrap();
    let wanted = app.get("/vi/customer/change-password.html").await;
    wanted
        .assert_status(303)
        .assert_header_contains("location", "/vi/customer/login");
    app.get("/vi/customer/login.html")
        .await
        .assert_ok()
        .assert_see(r#"action="http://localhost/vi/customer/login""#)
        .assert_see("Đăng nhập");

    app.post("/vi/customer/login")
        .with_cookies_from(&wanted)
        .form([("email", "ana@example.com"), ("password", support::customer::PASSWORD)])
        .await
        .assert_status(303)
        .assert_header("location", "/vi/customer/change-password.html");

    let mail = laravel::mail::fake();
    app.post("/vi/customer/password/email")
        .form([("email", "ana@example.com")])
        .await;
    let link = support::customer::letter_link(&mail, gp247_shop::storefront::application::mail::AccountMailKind::Reset)
        .expect("a link");
    assert!(link.contains("/vi/customer/password/reset/"), "{link}");
    app.get(support::customer::path_of(&link)).await.assert_ok();
}

/// The command adding the texts of these pages adds the missing ones only: a text the owner changed stays.
#[laravel::test(app = support::customer::create)]
async fn seeding_again_keeps_the_texts_the_owner_changed(app: Application) {
    customers_ready().await;
    db::query!("UPDATE gp247_languages SET text = 'Come in' WHERE code = 'customer.sign_in' AND location = 'en'")
        .update()
        .await
        .unwrap();
    db::query!("DELETE FROM gp247_languages WHERE code = 'customer.save' AND location = 'en'")
        .delete()
        .await
        .unwrap();

    app.command("gp247:seed-storefront").await.assert_exit_code(0);

    let texts: Vec<(String, String)> = db::query!(
        "SELECT code, text FROM gp247_languages
         WHERE code IN ('customer.sign_in', 'customer.save') AND location = 'en' ORDER BY code"
    )
    .select_as()
    .await
    .unwrap();
    assert_eq!(
        texts,
        [
            ("customer.save".to_string(), "Save".to_string()),
            ("customer.sign_in".to_string(), "Come in".to_string()),
        ]
    );
}
