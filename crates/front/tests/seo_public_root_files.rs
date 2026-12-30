//! Feature-Test: files the owner puts at the root of `public/` (an icon, `ads.txt`, a verification file) reach
//! visitors and crawlers at `/<file name>`, while robots.txt, the sitemaps, pages and the not-found page stay the
//! application's.
// @aidlc-unit seo
// @aidlc-story US-seo-public-root-files
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-seo-url-scheme

mod support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gp247_core::admin_shell::AdminStore;
use gp247_core::admin_shell::application::store_info::set_active;
use laravel::http::Method;
use laravel::testing::prelude::*;
use support::seo::{page, redirect, root_store, setting};

static SITE_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// The folder of a site of its own in the temporary directory, so no test writes into the crate's `public/`.
fn new_site() -> PathBuf {
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let site = std::env::temp_dir().join("gp247-front-sites").join(format!(
        "{}-{started}-{}",
        std::process::id(),
        SITE_COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(site.join("public")).expect("site folder");
    site
}

/// The test application running from a site folder of its own.
fn create() -> Application {
    support::configure()
        .with_env("APP_BASE_PATH", new_site().to_string_lossy().into_owned())
        .create()
}

/// Writes `public/<name>` of the site of the running test.
fn put(name: &str, content: &[u8]) {
    let path = laravel::config().app.public_path(name);
    std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    std::fs::write(path, content).expect("public file");
}

#[laravel::test(app = create)]
async fn a_file_at_the_root_of_the_public_folder_reaches_visitors_with_its_own_type(app: Application) {
    root_store().await;
    let files: [(&str, &str, &str); 4] = [
        ("favicon.ico", "image/x-icon", "icon-bytes"),
        ("ads.txt", "text/plain", "google.com, pub-1, DIRECT"),
        (
            "google1a2b3c.html",
            "text/html",
            "google-site-verification: google1a2b3c.html",
        ),
        ("BingSiteAuth.xml", "text/xml", "<users><user>1</user></users>"),
    ];
    for (name, _, content) in files {
        app.get(format!("/{name}")).await.assert_status(404);
        put(name, content.as_bytes());
    }
    for (name, kind, content) in files {
        let read = app.get(format!("/{name}")).await;
        read.assert_ok()
            .assert_header("content-type", kind)
            .assert_header("x-content-type-options", "nosniff")
            .assert_header_missing("set-cookie");
        assert_eq!(read.text(), content, "{name}");
        let asked = app.request(Method::HEAD, format!("/{name}")).await;
        asked
            .assert_ok()
            .assert_header("content-type", kind)
            .assert_header("content-length", &content.len().to_string());
        assert_eq!(asked.text(), "", "{name}");
    }
}

#[laravel::test(app = create)]
async fn a_file_wins_over_a_page_and_a_redirect_of_the_same_address(app: Application) {
    root_store().await;
    page("PAG-FILE", "landing", "Landing page", "", 1).await;
    redirect("/moved.html", "/landing.html", 1, "manual").await;
    app.get("/landing.html").await.assert_ok().assert_see("Landing page");
    app.get("/moved.html").await.assert_status(301);

    put("landing.html", b"the owner's landing file");
    put("moved.html", b"the owner's moved file");
    for (path, content) in [
        ("/landing.html", "the owner's landing file"),
        ("/moved.html", "the owner's moved file"),
    ] {
        let response = app.get(path).await;
        response.assert_ok();
        assert_eq!(response.text(), content, "{path}");
    }
}

#[laravel::test(app = create)]
async fn robots_txt_and_the_sitemaps_stay_the_ones_of_the_store_even_when_a_file_has_their_name(app: Application) {
    root_store().await;
    page("PAG-MAP", "in-the-map", "In the map", "", 1).await;
    setting(
        "seo_meta_settings",
        "seo.robots_txt",
        "User-agent: *\nDisallow: /written-in-admin/",
    )
    .await;
    for name in ["robots.txt", "sitemap.xml", "sitemap.css", "sitemap-pages-1.xml"] {
        put(name, b"left behind by the owner");
    }
    app.get("/robots.txt")
        .await
        .assert_ok()
        .assert_see("Disallow: /written-in-admin/")
        .assert_dont_see("left behind");
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_see("in-the-map")
        .assert_dont_see("left behind");
    for path in ["/sitemap.css", "/sitemap-pages-1.xml", "/ROBOTS.TXT"] {
        app.get(path).await.assert_dont_see("left behind");
    }
}

#[laravel::test(app = create)]
async fn hidden_files_folders_and_addresses_leaving_the_public_folder_are_not_served(app: Application) {
    root_store().await;
    put(".secret.txt", b"private-content");
    put("folder.d/inside.txt", b"private-content");
    put("two words.txt", b"private-content");
    std::fs::write(laravel::config().app.base_path.join("outside.txt"), "private-content").expect("outside file");
    for path in [
        "/.secret.txt",
        "/folder.d",
        "/two%20words.txt",
        "/..%2Foutside.txt",
        "/..%5Coutside.txt",
        "/%2e%2e%2foutside.txt",
    ] {
        app.get(path)
            .await
            .assert_status(404)
            .assert_dont_see("private-content");
    }
}

#[laravel::test(app = create)]
async fn the_files_stay_available_while_the_store_is_in_maintenance(app: Application) {
    root_store().await;
    put("ads.txt", b"google.com, pub-1, DIRECT");
    set_active(&AdminStore::root(), false).await.expect("close the store");
    app.get("/").await.assert_status(503);
    let response = app.get("/ads.txt").await;
    response.assert_ok();
    assert_eq!(response.text(), "google.com, pub-1, DIRECT");
}

#[laravel::test(app = create)]
async fn without_a_file_pages_the_indexnow_key_and_the_not_found_page_answer_as_before(app: Application) {
    root_store().await;
    page("PAG-PLAIN", "about-us", "About us", "", 1).await;
    let key = "0123456789abcdef0123456789abcdef";
    setting("seo_meta_settings", "seo.indexnow_enabled", "1").await;
    setting("seo_meta_settings", "seo.indexnow_key", key).await;
    app.get("/about-us.html").await.assert_ok().assert_see("About us");
    app.get(format!("/{key}.txt")).await.assert_ok().assert_see(key);
    app.get("/no-such-file.txt")
        .await
        .assert_status(404)
        .assert_see(r#"<section class="gp247-notfound">"#);
}
