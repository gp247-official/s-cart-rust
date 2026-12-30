//! Feature-Test: plugins and administrators extend screens through named hooks and layout blocks, and
//! templates customize what they need while the rest comes from the base screens.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-storefront-plugin-hooks
// @aidlc-story US-TPL-plugin-layout-block-views
// @aidlc-story US-TPL-005
// @aidlc-story US-TPL-008
// @aidlc-adr ADR-frontend-template-dev-named-blocks-and-hooks

mod support;

use laravel::testing::prelude::*;
use support::{insert_block, install, use_template};

/// A plugin's partial attached to a hook shows on the screen with the product's data.
#[laravel::test(app = support::create)]
async fn a_plugin_partial_on_a_hook_shows_on_the_screen_with_the_product(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("full").await.expect("install full");
    use_template("Full").await;
    app.get("/__theme/S02")
        .await
        .assert_ok()
        .assert_see(r#"<p class="rating">Rating of Classic &lt;b&gt;T-shirt&lt;/b&gt;</p>"#);
}

/// A hook nobody attached to prints nothing.
#[laravel::test(app = support::create)]
async fn a_hook_nobody_attached_to_prints_nothing(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("full").await.expect("install full");
    use_template("Full").await;
    app.get("/__theme/S02")
        .await
        .assert_ok()
        .assert_see(r#"<div class="hook-order">[]</div>"#);
}

/// A failing plugin partial is left out; the page and the other partials still show.
#[laravel::test(app = support::create)]
async fn a_failing_plugin_partial_is_left_out_and_the_page_still_shows(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("full").await.expect("install full");
    use_template("Full").await;
    let response = app.get("/__theme/S02").await;
    response.assert_ok().assert_see("Rating of");
    assert!(!response.text().contains("no_such_filter"));
}

/// A block an administrator placed shows at its position, on the pages it names, highest sort first.
#[laravel::test(app = support::create)]
async fn a_placed_block_shows_at_its_position_on_the_pages_it_names(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    insert_block("Mini", ["b1", "everywhere", "top", "*", "html", "<i>first</i>"], 10).await;
    insert_block("Mini", ["b2", "later", "top", "*", "html", "<i>second</i>"], 1).await;
    insert_block(
        "Mini",
        ["b3", "home-only", "bottom", "front_home", "html", "<i>home only</i>"],
        0,
    )
    .await;
    insert_block("Shop", ["b4", "other-template", "top", "*", "html", "<i>other</i>"], 0).await;
    let home = app.get("/__theme/F01").await;
    home.assert_ok()
        .assert_see(r#"<div class="mini-top"><i>first</i><i>second</i></div>"#)
        .assert_see(r#"<div class="mini-bottom"><i>home only</i></div>"#);
    assert!(!home.text().contains("<i>other</i>"));
    let page = app.get("/__theme/F02").await;
    page.assert_ok().assert_see("<i>first</i>");
    assert!(!page.text().contains("home only"));
}

/// A block view of the template wins over the plugin's block of the same name.
#[laravel::test(app = support::create)]
async fn a_template_block_wins_over_the_plugin_block_of_the_same_name(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("override").await.expect("install override");
    install("mini").await.expect("install mini");
    insert_block("Override", ["b1", "promo_box", "top", "*", "view", "promo_box"], 0).await;
    insert_block("Mini", ["b2", "promo_box", "top", "*", "view", "promo_box"], 0).await;
    use_template("Override").await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see("Template promo for Demo Store");
    use_template("Mini").await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see("Plugin promo for Demo Store");
}

/// A failing block is left out; the page still shows.
#[laravel::test(app = support::create)]
async fn a_failing_block_is_left_out_and_the_page_still_shows(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    insert_block("Mini", ["b1", "broken_box", "top", "*", "view", "broken_box"], 0).await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"<div class="mini-top"></div>"#);
}

/// A template writes its own macros and uses allowed filters to customize the display.
#[laravel::test(app = support::create)]
async fn a_template_uses_its_own_macros_and_allowed_filters(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"<span class="badge">NEW</span>"#)
        .assert_see("1 banner(s)");
}

/// A package overrides one shared component (breadcrumb) while the others still come from the base screens.
#[laravel::test(app = support::create)]
async fn a_package_overrides_one_shared_component_and_keeps_the_others_from_the_base(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("override").await.expect("install override");
    use_template("Override").await;
    let response = app.get("/__theme/F02").await;
    response
        .assert_ok()
        .assert_see(r#"<nav class="override-breadcrumb"><b>Home</b><b>About us</b></nav>"#)
        .assert_see(r#"<footer class="gp247-footer">"#);
    assert!(!response.text().contains("gp247-breadcrumb"));
}
