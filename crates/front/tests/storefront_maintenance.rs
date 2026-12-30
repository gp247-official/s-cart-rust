//! Feature-Test: while the owner keeps the store in maintenance, customers get the maintenance page with `503`
//! whatever they ask for, signed-in administrators still see the store with a reminder on top, and robots.txt, the
//! admin area and other stores keep working.
// @aidlc-unit storefront
// @aidlc-story US-DEP-005
// @aidlc-story US-SEO-maintenance-status
// @aidlc-adr ADR-storefront-maintenance-mode

mod support;

use gp247_core::admin_shell::AdminStore;
use gp247_core::admin_shell::application::store_info::set_active;
use laravel::db;
use laravel::testing::prelude::*;
use support::admin::{ADMIN, admin, create, owner, use_languages};
use support::insert_store;
use support::seo::{page, root_store, setting};

const VENDOR: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

/// Writes the maintenance texts of the root store in `lang`.
async fn texts(lang: &str, name: &str, content: &str, note: &str) {
    db::query!(
        "INSERT INTO gp247_admin_store_description (store_id, lang, name, maintain_content, maintain_note)
         VALUES ('1', {lang}, {name}, {content}, {note})
         ON CONFLICT (store_id, lang) DO UPDATE
            SET name = EXCLUDED.name, maintain_content = EXCLUDED.maintain_content, maintain_note = EXCLUDED.maintain_note"
    )
    .insert()
    .await
    .expect("texts");
}

/// Closes the root store, as the switch of the admin screen does.
async fn close() {
    set_active(&AdminStore::root(), false).await.expect("close the store");
}

#[laravel::test(app = create)]
async fn customers_read_the_maintenance_page_in_their_language(app: Application) {
    root_store().await;
    support::seed_translations().await;
    use_languages(&["en", "vi"]).await;
    texts(
        "en",
        "Tom & Co",
        "<h2>Back at 5</h2><script>alert(1)</script><img src=x onerror=alert(1)>",
        "Internal note",
    )
    .await;
    texts("vi", "Tiệm", "", "").await;
    page("PAG-MNT", "about-us", "About us", "", 1).await;
    app.get("/about-us.html").await.assert_ok();
    close().await;

    for path in ["/", "/about-us.html", "/no-such-page"] {
        app.get(path)
            .await
            .assert_status(503)
            .assert_header("retry-after", "3600")
            .assert_header("cache-control", "no-store")
            .assert_see("<h2>Back at 5</h2>")
            .assert_see("Tom &amp; Co")
            .assert_dont_see("<script>alert")
            .assert_dont_see("onerror")
            .assert_dont_see("Internal note")
            .assert_dont_see("About us");
    }

    app.get("/")
        .with_session(serde_json::json!({"locale": "vi"}))
        .await
        .assert_status(503)
        .assert_see("Cửa hàng sẽ sớm mở lại")
        .assert_see(r#"<html lang="vi""#)
        .assert_dont_see("Back at 5");
}

#[laravel::test(app = create)]
async fn a_script_asking_a_closed_store_is_told_why(app: Application) {
    root_store().await;
    close().await;
    app.get("/")
        .header("accept", "application/json")
        .await
        .assert_status(503)
        .assert_json_path("code", "store_maintenance")
        .assert_json_path("ok", false);
}

#[laravel::test(app = create)]
async fn an_administrator_keeps_seeing_the_store_with_a_reminder_on_top(app: Application) {
    root_store().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    page("PAG-MNT", "about-us", "About us", "", 1).await;
    app.get("/")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_dont_see("storefront-maintenance-note");
    close().await;

    let seen = app.get("/about-us.html").acting_as(&owner).await;
    seen.assert_ok()
        .assert_header("cache-control", "no-store, private")
        .assert_see("About us")
        .assert_see("Maintenance mode: customers see the maintenance page.");
    let html = seen.text();
    let body = html.find("<body").expect("body");
    let note = html.find("storefront-maintenance-note").expect("reminder");
    let header = html.find("<header").expect("header");
    assert!(body < note && note < header, "the reminder comes first");

    texts("en", "Shop", "", "Stock count until <b>5</b>").await;
    set_active(&AdminStore::root(), false).await.unwrap();
    app.get("/")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_see("Stock count until &lt;b&gt;5&lt;/b&gt;");

    set_active(&AdminStore::root(), true).await.unwrap();
    app.get("/").await.assert_ok().assert_dont_see("Stock count");
}

#[laravel::test(app = create)]
async fn a_locked_administrator_counts_as_a_customer(app: Application) {
    root_store().await;
    admin("locked", Some("administrator")).await;
    close().await;
    // WHY a real sign-in: `acting_as` would keep showing the account as it was before the lock.
    let visit = app
        .post(format!("{ADMIN}/auth/login"))
        .form([("username", "locked"), ("password", "Correct-Horse-9")])
        .await;
    visit.assert_redirect();
    app.get("/").with_cookies_from(&visit).await.assert_ok();
    db::query!("UPDATE gp247_admin_user SET status = 0 WHERE username = 'locked'")
        .update()
        .await
        .unwrap();
    app.get("/").with_cookies_from(&visit).await.assert_status(503);
}

#[laravel::test(app = create)]
async fn robots_txt_static_files_and_the_admin_area_stay_open(app: Application) {
    root_store().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    close().await;
    // WHY robots.txt: search engines read an error on it as "the whole site is off limits".
    for path in [
        "/robots.txt",
        "/vendor/front/theme/gp247-components.css",
        "/gp247_admin/auth/login",
    ] {
        app.get(path).await.assert_ok();
    }
    app.get(format!("{ADMIN}/store_info"))
        .acting_as(&owner)
        .await
        .assert_ok();
}

#[laravel::test(app = create)]
async fn the_sitemap_closes_with_the_pages_it_lists(app: Application) {
    root_store().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    let key = "0123456789abcdef0123456789abcdef";
    setting("seo_meta_settings", "seo.indexnow_enabled", "1").await;
    setting("seo_meta_settings", "seo.indexnow_key", key).await;
    let files = [
        "/sitemap.xml".to_string(),
        "/sitemap.css".to_string(),
        format!("/{key}.txt"),
    ];
    for path in &files {
        app.get(path.as_str()).await.assert_ok();
    }
    close().await;
    for path in files.iter().map(String::as_str).chain(["/sitemap-pages-1.xml"]) {
        app.get(path)
            .await
            .assert_status(503)
            .assert_header("retry-after", "3600");
    }
    app.get("/sitemap.xml")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_dont_see("storefront-maintenance-note");
}

#[laravel::test(app = create)]
async fn closing_one_store_leaves_the_others_open(app: Application) {
    root_store().await;
    insert_store(VENDOR, "vendor", "vendor.example.com", "").await;
    close().await;
    app.get("/").await.assert_status(503);
    app.get("http://vendor.example.com/").await.assert_ok();
}
