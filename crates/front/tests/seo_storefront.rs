//! Feature-Test: what search engines see on the front's storefront pages — the head of a CMS page, its own SEO
//! values, the not-found page, robots.txt and the sitemap of the store of the domain.
// @aidlc-unit seo
// @aidlc-story US-SEO-001
// @aidlc-story US-SEO-002
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-005
// @aidlc-story US-SEO-006
// @aidlc-story US-SEO-content-meta
// @aidlc-story US-SEO-content-index-control
// @aidlc-story US-SEO-store-single-owner-sitemap
// @aidlc-story US-SEO-robots-meta
// @aidlc-adr ADR-seo-head-resolution
// @aidlc-adr ADR-seo-url-scheme
// @aidlc-adr ADR-seo-sitemap-build

mod support;

use laravel::db;
use laravel::testing::prelude::*;
use support::{insert_store, use_template};

const OTHER_STORE: &str = "STO-01JSEO0000000000000000000A";

/// Adds an active CMS page of `store` with its English text.
async fn page(store: &str, id: &str, alias: &str, title: &str, description: &str) {
    db::query!(
        "INSERT INTO gp247_front_page (id, image, alias, status, store_id, updated_at)
         VALUES ({id}, '/data/page/a.jpg', {alias}, 1, {store}, '2026-12-01 10:00:00')"
    )
    .insert()
    .await
    .expect("insert page");
    db::query!(
        "INSERT INTO gp247_front_page_description (page_id, lang, name, keyword, description, content)
         VALUES ({id}, 'en', {title}, 'k1, k2', {description}, '<p>Hello</p>')"
    )
    .insert()
    .await
    .expect("insert page text");
}

/// Sets SEO of content `id` of `kind` (English row).
async fn seo_meta(kind: &str, id: &str, noindex: i32, title: &str, description: &str) {
    let rows = db::query!(
        "INSERT INTO gp247_front_seo_meta (type, content_id, noindex, nofollow) VALUES ({kind}, {id}, {noindex}, 0)
         RETURNING id"
    )
    .select_as::<i64>()
    .await
    .expect("insert seo meta");
    let meta = rows[0];
    db::query!(
        "INSERT INTO gp247_front_seo_meta_description (seo_meta_id, lang, title, description)
         VALUES ({meta}, 'en', {title}, {description})"
    )
    .insert()
    .await
    .expect("insert seo text");
}

/// A CMS page answers at `/<alias>.html` with its canonical address, Open Graph values and structured data.
#[laravel::test(app = support::create)]
async fn a_cms_page_is_served_at_its_html_address_with_canonical_and_structured_data(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    page("1", "PAG-SEO-1", "about-zz", "About ZZ", "All about ZZ").await;
    app.get("/about-zz.html")
        .await
        .assert_ok()
        .assert_see("<title>About ZZ</title>")
        .assert_see(r#"<link rel="canonical" href="http://localhost/about-zz.html">"#)
        .assert_see(r#"<meta property="og:url" content="http://localhost/about-zz.html">"#)
        .assert_see(r#"<meta name="description" content="All about ZZ">"#)
        .assert_see(r#"<meta property="og:image" content="http://localhost/data/page/a.jpg">"#)
        .assert_see(r#""@type":"Organization""#)
        .assert_see(r#""@type":"BreadcrumbList""#)
        .assert_dont_see(r#"<meta name="robots""#);
}

/// The SEO title and description an administrator set for a page replace its own, and `noindex` keeps it out of
/// search results.
#[laravel::test(app = support::create)]
async fn a_page_with_its_own_seo_values_shows_them_and_can_be_kept_out_of_search(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    page("1", "PAG-SEO-2", "own-seo-zz", "Plain title", "Plain description").await;
    seo_meta("page", "PAG-SEO-2", 1, "Typed SEO Title", "Typed SEO description").await;
    app.get("/own-seo-zz.html")
        .await
        .assert_ok()
        .assert_see("<title>Typed SEO Title</title>")
        .assert_see(r#"<meta name="description" content="Typed SEO description">"#)
        .assert_see(r#"<meta name="robots" content="noindex, follow">"#);
}

/// An address that matches no page shows the store's not-found page with status 404, whatever its shape.
#[laravel::test(app = support::create)]
async fn unknown_addresses_answer_the_not_found_page_with_status_404(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    for path in ["/no-such-page-zz.html", "/a/b/c/no-such-zz"] {
        app.get(path)
            .await
            .assert_status(404)
            .assert_see(r#"<section class="gp247-notfound">"#)
            .assert_see(r#"<header class="gp247-header">"#);
    }
}

/// A page of another store is not found on this store's domain.
#[laravel::test(app = support::create)]
async fn a_page_of_another_store_is_not_found_on_this_domain(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    insert_store(OTHER_STORE, "zz-other", "other-zz.example.com", "").await;
    page(OTHER_STORE, "PAG-SEO-3", "other-only-zz", "Other", "").await;
    app.get("/other-only-zz.html").await.assert_status(404);
}

/// robots.txt keeps crawlers out of the admin area and points at the sitemap.
#[laravel::test(app = support::create)]
async fn robots_txt_keeps_crawlers_out_of_the_admin_and_names_the_sitemap(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    app.get("/robots.txt")
        .await
        .assert_ok()
        .assert_header("content-type", "text/plain; charset=UTF-8")
        .assert_see("User-agent: *")
        .assert_see("Disallow: /gp247_admin/")
        .assert_see("Sitemap: http://localhost/sitemap.xml");
}

/// The sitemap lists the home page and the store's own indexable pages at their public addresses, never a
/// `noindex` page nor a page of another store.
#[laravel::test(app = support::create)]
async fn the_sitemap_lists_only_the_indexable_pages_of_the_store(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    insert_store(OTHER_STORE, "zz-other", "other-zz.example.com", "").await;
    page("1", "PAG-SEO-4", "listed-zz", "Listed", "").await;
    page("1", "PAG-SEO-5", "hidden-zz", "Hidden", "").await;
    seo_meta("page", "PAG-SEO-5", 1, "", "").await;
    page(OTHER_STORE, "PAG-SEO-6", "foreign-zz", "Foreign", "").await;
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_header("content-type", "application/xml; charset=UTF-8")
        .assert_see(r#"<?xml-stylesheet type="text/css" href="/sitemap.css"?>"#)
        .assert_see("<loc>http://localhost/</loc>")
        .assert_see("<loc>http://localhost/listed-zz.html</loc>")
        .assert_see("<lastmod>2026-12-01</lastmod>")
        .assert_dont_see("hidden-zz")
        .assert_dont_see("foreign-zz");
    app.get("/sitemap-pages-1.xml").await.assert_status(404);
    app.get("/sitemap.css")
        .await
        .assert_ok()
        .assert_header("cache-control", "public, max-age=86400");
}

/// An address dressed up as a storefront page never opens the admin area: it is simply not found.
#[laravel::test(app = support::create)]
async fn the_admin_area_has_no_storefront_alias(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    app.get("/gp247_admin.html").await.assert_status(404);
    app.get("/gp247_admin/auth/login.html").await.assert_status(404);
}

/// The not-found page stands for the missing address: its canonical is never the home page, which would merge the
/// two in search results.
#[laravel::test(app = support::create)]
async fn the_not_found_page_is_not_presented_as_the_home_page(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    app.get("/nowhere-zz.html")
        .await
        .assert_status(404)
        .assert_see(r#"<link rel="canonical" href="http://localhost/nowhere-zz.html">"#);
}

/// The content an administrator wrote in HTML keeps its formatting on the page; scripts, event handlers and unsafe
/// links in it never reach the visitor.
#[laravel::test(app = support::create)]
async fn the_content_of_a_page_keeps_its_formatting_without_anything_unsafe(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    page("1", "PAG-SEO-RICH", "rich-zz", "Rich", "").await;
    db::query!(
        "UPDATE gp247_front_page_description SET content = {CONTENT} WHERE page_id = 'PAG-SEO-RICH' AND lang = 'en'"
    )
    .update()
    .await
    .expect("set content");
    app.get("/rich-zz.html")
        .await
        .assert_ok()
        .assert_see("<h2>Our <strong>story</strong></h2>")
        .assert_see(r#"<a href="/contact""#)
        .assert_dont_see("evil-zz")
        .assert_dont_see("onerror");
}

/// HTML of a page with formatting, a script, an event handler and a `javascript:` link.
const CONTENT: &str = concat!(
    "<h2>Our <strong>story</strong></h2><p><a href=\"/contact\">Write to us</a></p>",
    "<script>evil-zz()</script><img src=\"/data/a.jpg\" onerror=\"alert(1)\"><a href=\"javascript:evil-zz()\">x</a>"
);

/// An address nobody has a page for leaves no copy behind: anybody could fill the cache with made-up addresses, and a page
/// added there later shows at once.
#[laravel::test(app = support::create)]
async fn a_made_up_address_is_not_remembered(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    app.get("/not-yet-zz.html").await.assert_status(404);
    // WHY straight into the table: the admin screen would tell the cache, and the address would be read again anyway.
    page("1", "PAG-SEO-LATE", "not-yet-zz", "Here now", "").await;
    app.get("/not-yet-zz.html").await.assert_ok().assert_see("Here now");
}
