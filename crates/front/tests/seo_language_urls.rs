//! Feature-Test: storefront addresses carrying the language (`GP247_SEO_LANG`) — the page in the language of its
//! address, hreflang alternates for search engines, and switching language without leaving the page.
// @aidlc-unit seo
// @aidlc-story US-SEO-003
// @aidlc-story US-SEO-002
// @aidlc-adr ADR-seo-url-scheme
// @aidlc-adr ADR-seo-head-resolution

mod support;

use laravel::db;
use laravel::testing::prelude::*;
use support::use_template;

/// Test application with the language in storefront URLs.
fn create_with_language_urls() -> Application {
    support::configure().with_env("GP247_SEO_LANG", "true").create()
}

/// Makes English and Vietnamese the active languages and adds a page with both texts.
async fn bilingual_page() {
    db::query!("UPDATE gp247_admin_language SET status = 0")
        .update()
        .await
        .expect("reset languages");
    for (code, name) in [("en", "English"), ("vi", "Tiếng Việt")] {
        db::query!(
            "INSERT INTO gp247_admin_language (name, code, status, sort) VALUES ({name}, {code}, 1, 0)
             ON CONFLICT DO NOTHING"
        )
        .insert()
        .await
        .expect("insert language");
        db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code = {code}")
            .update()
            .await
            .expect("activate language");
    }
    db::query!(
        "INSERT INTO gp247_front_page (id, image, alias, status, store_id) VALUES ('PAG-SEO-L1', '', 'about-zz', 1, '1')"
    )
    .insert()
    .await
    .expect("insert page");
    for (lang, title) in [("en", "About us ZZ"), ("vi", "Giới thiệu ZZ")] {
        db::query!(
            "INSERT INTO gp247_front_page_description (page_id, lang, name, keyword, description, content)
             VALUES ('PAG-SEO-L1', {lang}, {title}, '', '', '')"
        )
        .insert()
        .await
        .expect("insert page text");
    }
}

/// A page opened at its Vietnamese address shows the Vietnamese text and tells search engines where each language
/// lives, with the store's language as the default.
#[laravel::test(app = create_with_language_urls)]
async fn a_page_opens_in_the_language_of_its_address_with_hreflang_alternates(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    bilingual_page().await;
    app.get("/vi/about-zz.html")
        .await
        .assert_ok()
        .assert_see("Giới thiệu ZZ")
        .assert_see(r#"<link rel="canonical" href="http://localhost/vi/about-zz.html">"#)
        .assert_see(r#"<link rel="alternate" hreflang="en" href="http://localhost/en/about-zz.html">"#)
        .assert_see(r#"<link rel="alternate" hreflang="vi" href="http://localhost/vi/about-zz.html">"#)
        .assert_see(r#"<link rel="alternate" hreflang="x-default" href="http://localhost/en/about-zz.html">"#);
    app.get("/en/about-zz.html").await.assert_ok().assert_see("About us ZZ");
}

/// The home page has one address for every language, so it lists no alternates.
#[laravel::test(app = create_with_language_urls)]
async fn the_home_page_has_no_language_alternates(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    bilingual_page().await;
    app.get("/")
        .await
        .assert_ok()
        .assert_see(r#"<link rel="canonical" href="http://localhost/">"#)
        .assert_dont_see(r#"hreflang="#);
}

/// Switching language from a page lands on the same page in the new language.
#[laravel::test(app = create_with_language_urls)]
async fn switching_language_keeps_the_visitor_on_the_same_page(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    bilingual_page().await;
    app.get("/locale/vi")
        .header("referer", "http://localhost/en/about-zz.html")
        .await
        .assert_redirect_to("/vi/about-zz.html");
}
