//! Feature-Test: admin screens get their labels from the language rows of the admin locale, through a dictionary
//! whose address changes whenever a translation does.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-007
// @aidlc-adr ADR-admin-shell-admin-client-i18n

mod support;

use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const LOGIN: &str = "/gp247_admin/auth/login";

/// Dictionary address and version the sign-in page announces.
async fn announced_dictionary(app: &Application) -> (String, u64) {
    let page = app.get(LOGIN).await.assert_ok().assert_inertia();
    let i18n = &page.page().props["i18n"];
    let url = i18n["url"].as_str().expect("dictionary url").to_string();
    let version = i18n["version"].as_u64().expect("dictionary version");
    (url, version)
}

/// Text of `key` in a dictionary response (keys contain dots, so JSON paths cannot reach them).
fn label(response: &TestResponse, key: &str) -> Option<String> {
    response
        .json()
        .get(key)
        .and_then(|text| text.as_str())
        .map(str::to_string)
}

/// The announced dictionary holds the admin labels of the locale, not the storefront ones, and may be kept.
#[laravel::test(app = support::create)]
async fn the_admin_dictionary_holds_admin_labels_and_is_cached_by_version(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let (url, version) = announced_dictionary(&app).await;
    assert!(url.ends_with(&format!("/gp247_admin/i18n/en/{version}")), "{url}");

    let dictionary = app.get(url.as_str()).await;
    dictionary
        .assert_ok()
        .assert_header("cache-control", "private, max-age=31536000, immutable");
    assert_eq!(label(&dictionary, "admin.logout").as_deref(), Some("Logout"));
    assert_eq!(
        label(&dictionary, "about.page_title"),
        None,
        "storefront labels stay out"
    );
}

/// Label groups a package declares for its admin screens (the extension screens' `plugin.*`) reach the browser;
/// groups nobody declares stay out.
#[laravel::test(app = support::create)]
async fn the_admin_dictionary_carries_the_label_groups_packages_declare(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let (url, _) = announced_dictionary(&app).await;
    let dictionary = app.get(url.as_str()).await;
    dictionary.assert_ok();
    assert_eq!(
        label(&dictionary, "plugin.manager.title").as_deref(),
        Some("Extensions")
    );
    assert_eq!(label(&dictionary, "about.page_title"), None);
}

/// Editing a translation gives the dictionary a new address; the old address, or one this server has not
/// loaded yet, may not be kept.
#[laravel::test(app = support::create)]
async fn editing_a_translation_moves_the_dictionary_to_a_new_address(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let (old_url, old_version) = announced_dictionary(&app).await;

    db::query!("UPDATE gp247_languages SET text = 'Sign out' WHERE code = 'admin.logout' AND location = 'en'")
        .update()
        .await
        .unwrap();
    laravel::resolve::<CoreTranslations>()
        .await
        .unwrap()
        .invalidate()
        .await
        .unwrap();

    let (new_url, new_version) = announced_dictionary(&app).await;
    assert!(new_version > old_version, "{old_version} -> {new_version}");
    let current = app.get(new_url.as_str()).await;
    assert_eq!(label(&current, "admin.logout").as_deref(), Some("Sign out"));
    let stale = app.get(old_url.as_str()).await;
    stale.assert_ok().assert_header("cache-control", "no-cache");
    assert_eq!(label(&stale, "admin.logout").as_deref(), Some("Sign out"));
    let ahead = new_url.replace(&format!("/{new_version}"), &format!("/{}", new_version + 5));
    app.get(ahead.as_str())
        .await
        .assert_ok()
        .assert_header("cache-control", "no-cache");
}

/// Another admin locale gets its own labels, with English for those not translated yet.
#[laravel::test(app = support::create)]
async fn a_vietnamese_dictionary_falls_back_to_english_for_missing_labels(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    db::query!("DELETE FROM gp247_languages WHERE code = 'admin.logout' AND location = 'vi'")
        .update()
        .await
        .unwrap();
    laravel::resolve::<CoreTranslations>()
        .await
        .unwrap()
        .invalidate()
        .await
        .unwrap();
    let (_, version) = announced_dictionary(&app).await;

    let dictionary = app.get(format!("/gp247_admin/i18n/vi/{version}")).await;
    dictionary.assert_ok();
    assert_eq!(
        label(&dictionary, "admin.password_reset").as_deref(),
        Some("Đặt lại mật khẩu")
    );
    assert_eq!(label(&dictionary, "admin.logout").as_deref(), Some("Logout"));
}

/// A malformed locale has no dictionary; a path that is not a well-formed admin path is refused outright.
#[laravel::test(app = support::create)]
async fn a_malformed_locale_has_no_dictionary(app: Application) {
    app.get("/gp247_admin/i18n/..%2Fetc/1").await.assert_forbidden();
    app.get("/gp247_admin/i18n/not-a-locale-at-all/1")
        .await
        .assert_not_found();
}
