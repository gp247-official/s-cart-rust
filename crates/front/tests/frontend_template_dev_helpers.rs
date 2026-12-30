//! Feature-Test: templates link to published routes, carry the session's CSRF field, and show prices and texts
//! as the visitor's currency and language require.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers

mod support;

use laravel::testing::prelude::*;
use support::{install, seed_translations, use_template};

/// A template links to storefront routes a crate published, with the arguments it passes.
#[laravel::test(app = support::create)]
async fn a_template_links_to_published_storefront_routes(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("full").await.expect("install full");
    use_template("Full").await;
    app.get("/__theme/S02")
        .await
        .assert_ok()
        .assert_see(r#"<a class="product-link" href="/product/classic-t-shirt">"#)
        .assert_see(r#"<footer><a href="http://localhost">"#);
}

/// A form in a template carries the CSRF field of the visitor's session.
#[laravel::test(app = support::create)]
async fn a_template_form_carries_the_session_csrf_field(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("full").await.expect("install full");
    use_template("Full").await;
    let response = app.get("/__theme/U01").await;
    response
        .assert_ok()
        .assert_see(r#"<input type="hidden" name="_token" value=""#);
    assert!(
        !response.text().contains(r#"name="_token" value="""#),
        "the token is empty"
    );
}

/// Prices show in the format of the currency the visitor is viewing.
#[laravel::test(app = support::create)]
async fn prices_show_in_the_format_of_the_viewed_currency(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("full").await.expect("install full");
    use_template("Full").await;
    app.get("/__theme/S02")
        .await
        .assert_ok()
        .assert_see(r#"<p class="price">$15.00</p>"#);
    app.get("/__theme/S02/vnd")
        .await
        .assert_ok()
        .assert_see(r#"<p class="price">15₫</p>"#);
}

/// Texts show in the language the visitor chose.
#[laravel::test(app = support::create)]
async fn texts_show_in_the_chosen_language(app: Application) {
    gp247_core::testing::assert_test_database().await;
    seed_translations().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(">Home</a></footer>");
    app.get("/__theme/F01/vi")
        .await
        .assert_ok()
        .assert_see(">Trang chủ</a></footer>");
}
