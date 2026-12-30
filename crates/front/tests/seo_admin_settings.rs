//! Feature-Test: the SEO settings an administrator changes — verification codes, title templates, robots.txt and
//! the JSON-LD switch on "Meta & JSON-LD", the sources and exclusions on "Sitemap.xml" — and what the storefront
//! shows afterwards.
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-005
// @aidlc-story US-SEO-site-verification
// @aidlc-story US-SEO-title-template
// @aidlc-adr ADR-seo-admin-panel-integration
// @aidlc-adr ADR-seo-sitemap-build

mod support;

use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, admin, assert_front_page, create, owner};
use support::seo::{page, root_store, setting_value};

/// The "Meta & JSON-LD" screen opens with the default robots.txt, JSON-LD on and one title template per content
/// type plus the one of every other page.
#[laravel::test(app = create)]
async fn the_meta_screen_opens_with_the_defaults_of_the_store(app: Application) {
    root_store().await;
    let owner = owner().await;
    let screen = app
        .get(format!("{ADMIN}/seo_meta"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&screen, "front::seo/MetaSettings");
    screen
        .equals("jsonldEnabled", true)
        .equals("verifyGoogle", "")
        .equals("indexNow.enabled", false)
        .equals("titleTemplates.0.kind", "page")
        .equals("titleTemplates.1.kind", "ghost")
        .equals("titleTemplates.2.kind", "default");
}

/// A verification code — typed alone or pasted as the whole meta tag — is printed on every storefront page; a
/// value that is not a code is refused on its field and nothing is saved.
#[laravel::test(app = create)]
async fn a_verification_code_reaches_the_storefront_and_a_wrong_one_is_refused(app: Application) {
    root_store().await;
    let owner = owner().await;
    page("PAG-SET-1", "verify-zz", "Verify", "", 1).await;
    app.post(format!("{ADMIN}/seo_meta"))
        .acting_as(&owner)
        .json(json!({
            "robots_txt": "",
            "jsonld_enabled": true,
            "verify_google": r#"<meta name="google-site-verification" content="g00gle-Code_1" />"#,
            "verify_bing": "B1NGCODE",
            "title_templates": []
        }))
        .await
        .assert_redirect();
    app.get("/verify-zz.html")
        .await
        .assert_ok()
        .assert_see(r#"<meta name="google-site-verification" content="g00gle-Code_1">"#)
        .assert_see(r#"<meta name="msvalidate.01" content="B1NGCODE">"#);

    app.post(format!("{ADMIN}/seo_meta"))
        .acting_as(&owner)
        .json(json!({ "verify_google": "not a code <script>", "verify_bing": "", "title_templates": [] }))
        .await
        .assert_invalid(&["verify_google"]);
    assert_eq!(
        setting_value("seo.verify_google").await.as_deref(),
        Some("g00gle-Code_1")
    );
}

/// The title template of a content type shapes the title of its pages, the default one every other page; a
/// template without `{title}` is refused.
#[laravel::test(app = create)]
async fn title_templates_shape_the_titles_by_type_of_page(app: Application) {
    root_store().await;
    let owner = owner().await;
    page("PAG-SET-2", "tpl-zz", "Our story", "", 1).await;
    app.post(format!("{ADMIN}/seo_meta"))
        .acting_as(&owner)
        .json(json!({
            "title_templates": [
                { "kind": "page", "value": "{title} — read at {site}" },
                { "kind": "default", "value": "{title} | ZZ" },
                { "kind": "no-such-type", "value": "{title} ignored" }
            ]
        }))
        .await
        .assert_redirect();
    app.get("/tpl-zz.html")
        .await
        .assert_ok()
        .assert_see("<title>Our story — read at ");
    assert_eq!(setting_value("seo.title_template.no-such-type").await, None);

    app.post(format!("{ADMIN}/seo_meta"))
        .acting_as(&owner)
        .json(json!({ "title_templates": [ { "kind": "page", "value": "No placeholder" } ] }))
        .await
        .assert_invalid(&["title_templates.page"]);
    assert_eq!(
        setting_value("seo.title_template.page").await.as_deref(),
        Some("{title} — read at {site}")
    );
}

/// The robots.txt an administrator typed is served as is; switching JSON-LD off removes the structured data from
/// the pages.
#[laravel::test(app = create)]
async fn robots_txt_and_the_json_ld_switch_follow_the_settings(app: Application) {
    root_store().await;
    let owner = owner().await;
    page("PAG-SET-3", "ld-zz", "Structured", "", 1).await;
    app.get("/ld-zz.html")
        .await
        .assert_ok()
        .assert_see("application/ld+json");
    app.post(format!("{ADMIN}/seo_meta"))
        .acting_as(&owner)
        .json(json!({
            "robots_txt": "User-agent: *\nDisallow: /private-zz/",
            "jsonld_enabled": false,
            "title_templates": []
        }))
        .await
        .assert_redirect();
    app.get("/robots.txt")
        .await
        .assert_ok()
        .assert_see("Disallow: /private-zz/")
        .assert_dont_see("Disallow: /gp247_admin/");
    app.get("/ld-zz.html")
        .await
        .assert_ok()
        .assert_dont_see("application/ld+json");

    app.post(format!("{ADMIN}/seo_meta"))
        .acting_as(&owner)
        .json(json!({ "robots_txt": "x".repeat(501), "title_templates": [] }))
        .await
        .assert_invalid(&["robots_txt"]);
}

/// The sitemap screen lists the registered sources; an alias pattern keeps pages out of the sitemap, and a source
/// switched off removes all of its addresses.
#[laravel::test(app = create)]
async fn the_sitemap_follows_the_sources_and_exclusions_of_the_screen(app: Application) {
    root_store().await;
    let owner = owner().await;
    page("PAG-SET-4", "keep-zz", "Keep", "", 1).await;
    page("PAG-SET-5", "old-promo-zz", "Old promo", "", 1).await;
    let screen = app
        .get(format!("{ADMIN}/seo_sitemap"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&screen, "front::seo/SitemapSettings");
    screen
        .equals("sources.0.key", "pages")
        .equals("sources.0.enabled", true)
        .equals("sitemapUrl", "http://localhost/sitemap.xml");

    app.post(format!("{ADMIN}/seo_sitemap"))
        .acting_as(&owner)
        .json(json!({ "enabled_sources": ["pages"], "exclude_aliases": "old-*\n" }))
        .await
        .assert_redirect();
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_see("<loc>http://localhost/keep-zz.html</loc>")
        .assert_dont_see("old-promo-zz");

    app.post(format!("{ADMIN}/seo_sitemap"))
        .acting_as(&owner)
        .json(json!({ "enabled_sources": [], "exclude_aliases": "" }))
        .await
        .assert_redirect();
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_dont_see("keep-zz")
        .assert_dont_see("old-promo-zz");

    app.post(format!("{ADMIN}/seo_sitemap/rebuild"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();
    app.post(format!("{ADMIN}/seo_sitemap"))
        .acting_as(&owner)
        .json(json!({ "enabled_sources": ["pages"], "exclude_aliases": "y".repeat(501) }))
        .await
        .assert_invalid(&["exclude_aliases"]);
}

/// An administrator without a role holding these screens cannot open or change the SEO settings.
#[laravel::test(app = create)]
async fn the_seo_screens_are_closed_to_an_administrator_without_the_permission(app: Application) {
    root_store().await;
    let stranger = admin("stranger", None).await;
    for screen in ["seo_meta", "seo_sitemap", "seo_redirect", "seo_not_found", "seo_audit"] {
        app.get(format!("{ADMIN}/{screen}"))
            .acting_as(&stranger)
            .await
            .assert_forbidden();
    }
    app.post(format!("{ADMIN}/seo_meta"))
        .acting_as(&stranger)
        .json(json!({ "verify_google": "abc", "title_templates": [] }))
        .await
        .assert_forbidden();
    assert_eq!(setting_value("seo.verify_google").await, None);
}

/// Saving the screen without touching the pre-filled robots.txt keeps the store on the default text, so it goes
/// on following the platform (the admin address it hides may change).
#[laravel::test(app = create)]
async fn saving_the_prefilled_robots_txt_keeps_the_default(app: Application) {
    root_store().await;
    let owner = owner().await;
    let default = gp247_front::seo::domain::robots_txt::default_text("gp247_admin");
    app.post(format!("{ADMIN}/seo_meta"))
        .acting_as(&owner)
        .json(json!({ "robots_txt": default, "jsonld_enabled": true, "title_templates": [] }))
        .await
        .assert_redirect();
    assert_eq!(setting_value("seo.robots_txt").await.unwrap_or_default(), "");
    app.get("/robots.txt")
        .await
        .assert_ok()
        .assert_see("Disallow: /gp247_admin/");
}

/// An exclusion pattern that can match nothing (a range written backwards) leaves the sitemap complete instead of
/// emptying it.
#[laravel::test(app = create)]
async fn a_broken_exclusion_pattern_never_empties_the_sitemap(app: Application) {
    root_store().await;
    let owner = owner().await;
    page("PAG-SET-6", "still-here-zz", "Still here", "", 1).await;
    app.post(format!("{ADMIN}/seo_sitemap"))
        .acting_as(&owner)
        .json(json!({ "enabled_sources": ["pages"], "exclude_aliases": "[z-a]*" }))
        .await
        .assert_redirect();
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_see("still-here-zz.html");
}

/// The screen links to the website information, whose name, logo and share image the structured data shows, for
/// administrators who may open it only.
#[laravel::test(app = create)]
async fn the_meta_screen_links_to_the_website_information_for_those_who_may_open_it(app: Application) {
    root_store().await;
    let owner = owner().await;
    let screen = format!("{ADMIN}/seo_meta");
    app.get(screen.as_str())
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("storeInfoUrl", format!("{ADMIN}/store_info"));
    let writer = admin("writer", None).await;
    let permission = laravel::db::query!(
        "INSERT INTO gp247_admin_permission (name, slug, http_uri) VALUES ('Meta', 'seo.meta', 'ANY::gp247_admin/seo_meta/*')
         RETURNING id"
    )
    .scalar::<i32>()
    .await
    .unwrap()
    .unwrap();
    laravel::db::query!(
        "INSERT INTO gp247_admin_user_permission (user_id, permission_id) VALUES ('AU-writer', {permission})"
    )
    .update()
    .await
    .unwrap();
    laravel::resolve::<gp247_core::rbac::application::snapshot::RbacStore>()
        .await
        .unwrap()
        .invalidate()
        .await
        .unwrap();
    app.get(screen.as_str())
        .acting_as(&writer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("storeInfoUrl", serde_json::Value::Null);
}
