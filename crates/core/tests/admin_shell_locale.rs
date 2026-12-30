//! Feature-Test: the administrator picks the admin language in the switcher; it is kept for the session, every admin
//! page and server message follows it, and only active languages can be picked.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-007
// @aidlc-adr ADR-admin-shell-admin-client-i18n

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const LOGIN: &str = "/gp247_admin/auth/login";
const GENERAL: &str = "/gp247_admin/config/general";
const SWITCH: &str = "/gp247_admin/locale";

/// A signed-in administrator, on a site with the default languages (English, Vietnamese, Japanese).
async fn administrator() -> AdminUser {
    support::seed_translations().await;
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("administrator");
    support::grant_role(&admin, "administrator").await;
    admin
}

/// Every admin page announces the languages of the switcher and the language in use, English by default.
#[laravel::test(app = support::create)]
async fn every_admin_page_offers_the_active_languages(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;

    let page = app.get(LOGIN).await.assert_ok().assert_inertia();
    page.equals("locale", "en").equals(
        "locales",
        json!([
            { "code": "en", "name": "English", "rtl": false },
            { "code": "vi", "name": "Tiếng Việt", "rtl": false },
            { "code": "ja", "name": "日本語", "rtl": false },
        ]),
    );
    let url = page.page().props["i18n"]["url"].as_str().expect("dictionary url");
    assert!(url.contains("/gp247_admin/i18n/en/"), "{url}");
}

/// The language picked in the switcher is kept for the session: the next page and the messages the server writes
/// are in that language.
#[laravel::test(app = support::create)]
async fn an_administrator_works_in_the_language_chosen_in_the_switcher(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let switched = app
        .post(SWITCH)
        .from(GENERAL)
        .acting_as(&admin)
        .form([("code", "vi")])
        .await;
    switched.assert_redirect_to(GENERAL).assert_session_has("locale", "vi");

    let page = app
        .get(GENERAL)
        .acting_as(&admin)
        .with_cookies_from(&switched)
        .await
        .assert_ok()
        .assert_inertia();
    let url = page.page().props["i18n"]["url"]
        .as_str()
        .expect("dictionary url")
        .to_string();
    page.equals("locale", "vi");
    assert!(url.contains("/gp247_admin/i18n/vi/"), "{url}");

    app.post(GENERAL)
        .from(GENERAL)
        .acting_as(&admin)
        .with_session(json!({ "locale": "vi" }))
        .form([("values[ADMIN_NAME]", "Cửa hàng")])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .flash("status", "Đã lưu thiết lập.");
}

/// A guest can read the sign-in screen in another language.
#[laravel::test(app = support::create)]
async fn a_guest_switches_the_language_of_the_sign_in_screen(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;

    app.post(SWITCH)
        .from(LOGIN)
        .form([("code", "ja")])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .equals("locale", "ja");
}

/// A language that is not offered cannot be picked, and the language in use (English, written back to the session
/// as in S-Cart PHP) does not change.
#[laravel::test(app = support::create)]
async fn a_language_that_is_not_offered_is_refused(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.post(SWITCH)
        .from(GENERAL)
        .acting_as(&admin)
        .form([("code", "fr")])
        .await
        .assert_redirect_back_with_errors(&["code"])
        .assert_session_has("locale", "en");
}

/// A language switched off after it was picked gives way to the store's language, then the first active one.
#[laravel::test(app = support::create)]
async fn a_language_switched_off_falls_back_to_the_store_language(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    db::query!("UPDATE gp247_admin_language SET status = 0 WHERE code = 'ja'")
        .update()
        .await
        .unwrap();
    support::insert_store("1", "root", "shop.example.test").await;
    db::query!("UPDATE gp247_admin_store SET language = 'vi' WHERE id = '1'")
        .update()
        .await
        .unwrap();

    let page = app
        .get(GENERAL)
        .acting_as(&admin)
        .with_session(json!({ "locale": "ja" }))
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("locale", "vi");

    db::query!("UPDATE gp247_admin_store SET language = 'ja' WHERE id = '1'")
        .update()
        .await
        .unwrap();
    app.get(GENERAL)
        .acting_as(&admin)
        .with_session(json!({ "locale": "ja" }))
        .await
        .assert_ok()
        .assert_inertia()
        .equals("locale", "en");
}
