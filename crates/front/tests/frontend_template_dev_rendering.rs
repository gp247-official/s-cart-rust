//! Feature-Test: every store gets a page — from its template, from the platform base screens, or a safe error
//! page — and visitor text is always escaped.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-template-vendor-resident
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-story US-TPL-002
// @aidlc-adr ADR-frontend-template-dev-screen-resolution-fallback
// @aidlc-adr ADR-frontend-template-dev-theme-sandbox-engine

mod support;

use laravel::testing::prelude::*;
use support::{insert_store, install, place_unvalidated, use_template};

const VENDOR_ID: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";
const VENDOR_DOMAIN: &str = "vendor.example.com";

/// A site with no template installed still shows its pages with the platform base screens.
#[laravel::test(app = support::create)]
async fn a_site_without_any_template_shows_pages_with_the_base_screens(app: Application) {
    gp247_core::testing::assert_test_database().await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"<section class="gp247-home">"#)
        .assert_see("/vendor/front/theme/gp247-components.css")
        .assert_see("Demo Store");
}

/// The base screens render every screen they have with the data map's sample context.
#[laravel::test(app = support::create)]
async fn the_base_screens_render_every_screen_they_have_with_the_sample_data(app: Application) {
    gp247_core::testing::assert_test_database().await;
    app.get("/__theme/F01").await.assert_ok();
    app.get("/__theme/F02")
        .await
        .assert_ok()
        .assert_see("<p>We sell good things.</p>")
        .assert_see(r#"<nav class="gp247-breadcrumb""#);
    app.get("/__theme/F04")
        .await
        .assert_not_found()
        .assert_see("gp247-notfound");
}

/// A screen the template lacks is shown by the base screen inside the template's layout.
#[laravel::test(app = support::create)]
async fn a_screen_the_template_lacks_shows_the_base_screen_inside_the_template_layout(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    app.get("/__theme/F02")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="mini 1.0""#)
        .assert_see(r#"<article class="gp247-page">"#);
}

/// A screen no template provides answers with the not-found screen of the template.
#[laravel::test(app = support::create)]
async fn a_screen_nobody_provides_answers_with_the_not_found_screen(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    app.get("/__theme/S04")
        .await
        .assert_not_found()
        .assert_see(r#"data-theme="mini 1.0""#)
        .assert_see("mini-notfound");
}

/// A store that chose another template sees that template; each store sees its own.
#[laravel::test(app = support::create)]
async fn a_store_that_chose_another_template_sees_that_template(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini");
    install("shop").await.expect("install shop");
    use_template("Shop").await;
    insert_store(VENDOR_ID, "vendor", VENDOR_DOMAIN, "Mini").await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="shop 1.0""#);
    app.get(format!("http://{VENDOR_DOMAIN}/__theme/F01"))
        .await
        .assert_ok()
        .assert_see(r#"data-theme="mini 1.0""#);
}

/// A store whose template is not installed falls back to the base screens.
#[laravel::test(app = support::create)]
async fn a_store_whose_template_is_not_installed_sees_the_base_screens(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("NotInstalled").await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"<section class="gp247-home">"#);
}

/// Visitor-visible text containing HTML tags is shown escaped, never as markup.
#[laravel::test(app = support::create)]
async fn text_with_html_tags_is_shown_escaped(app: Application) {
    gp247_core::testing::assert_test_database().await;
    let response = app.get("/__theme/F02/xss").await;
    response
        .assert_ok()
        .assert_see("&lt;img src=x onerror=alert(1)&gt;")
        .assert_see("&lt;script&gt;alert(&#039;store&#039;)&lt;/script&gt;");
    let html = response.text();
    assert!(
        !html.contains("<img src=x") && !html.contains("<script>alert"),
        "{html}"
    );
}

/// A package edited by hand into an endless loop still returns a page (base screen), and the server keeps
/// serving afterwards.
#[laravel::test(app = support::create_production)]
async fn a_template_broken_by_an_endless_loop_still_returns_a_page(app: Application) {
    gp247_core::testing::assert_test_database().await;
    place_unvalidated("loop", "Loop", "1.0").await;
    use_template("Loop").await;
    for _ in 0..2 {
        let response = app.get("/__theme/F01").await;
        response.assert_ok().assert_see(r#"<section class="gp247-home">"#);
        assert!(!response.text().contains(r#"data-theme="loop""#));
    }
    app.get("/__theme/F02")
        .await
        .assert_ok()
        .assert_see(r#"<article class="gp247-page">"#);
}

/// In development a failing template screen shows the engine's error, escaped, with status 500.
#[laravel::test(app = support::create)]
async fn in_development_a_failing_template_screen_shows_its_error(app: Application) {
    gp247_core::testing::assert_test_database().await;
    place_unvalidated("loop", "Loop", "1.0").await;
    use_template("Loop").await;
    app.get("/__theme/F02")
        .await
        .assert_server_error()
        .assert_see("Theme error")
        .assert_see("missing_variable");
}
