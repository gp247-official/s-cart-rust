//! Feature-Test: SEO on the Pages screen — the SEO panel is saved with the page and shown by the storefront, a
//! changed alias keeps the old address alive, a deleted page leaves no SEO row — and IndexNow: once switched on,
//! search engines are told the addresses of saved pages, and the key file is served.
// @aidlc-unit seo
// @aidlc-story US-SEO-content-meta
// @aidlc-story US-SEO-content-index-control
// @aidlc-story US-SEO-alias-auto-redirect
// @aidlc-story US-SEO-indexnow
// @aidlc-adr ADR-seo-admin-panel-integration
// @aidlc-adr ADR-seo-url-lifecycle-events

mod support;

use laravel::db;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::admin::{ADMIN, create, owner, use_languages};
use support::seo::{redirect_from, root_store, seo_rows, setting_value};

/// A page form with `alias`, an English title and the SEO panel `seo`.
fn form(alias: &str, seo: Value) -> Value {
    json!({
        "alias": alias, "image": "/data/page/a.jpg", "status": "1",
        "descriptions": [ { "lang": "en", "name": "Plain title", "description": "Plain description" } ],
        "seo": seo
    })
}

/// A panel with English texts.
fn panel(noindex: bool, title: &str, description: &str, canonical: &str) -> Value {
    json!({
        "noindex": noindex, "nofollow": false, "og_image": "/data/share-zz.png",
        "desc": [ { "lang": "en", "title": title, "description": description, "canonical": canonical } ]
    })
}

/// Id of the page at `alias`.
async fn page_id(alias: &str) -> String {
    db::query!("SELECT id FROM gp247_front_page WHERE alias = {alias}")
        .scalar::<String>()
        .await
        .expect("read page")
        .expect("page exists")
}

/// The panel's title, description, share image and noindex switch are saved with the page, shown on its
/// storefront address and reopened on the form; emptying the panel goes back to the page's own values.
#[laravel::test(app = create)]
async fn the_seo_panel_of_a_page_is_saved_and_shown_on_the_storefront(app: Application) {
    root_store().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(form(
            "panel-zz",
            panel(true, "Typed SEO title", "Typed SEO description", ""),
        ))
        .await
        .assert_redirect();
    let id = page_id("panel-zz").await;
    assert_eq!(seo_rows("page", &id).await, 1);
    app.get("/panel-zz.html")
        .await
        .assert_ok()
        .assert_see("<title>Typed SEO title</title>")
        .assert_see(r#"<meta name="description" content="Typed SEO description">"#)
        .assert_see(r#"<meta property="og:image" content="http://localhost/data/share-zz.png">"#)
        .assert_see(r#"<meta name="robots" content="noindex, follow">"#);
    app.get(format!("{ADMIN}/page?edit={id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("seo.noindex", true)
        .equals("seo.og_image", "/data/share-zz.png")
        .equals("seo.desc.en.title", "Typed SEO title")
        .equals("seo.urls.en", "http://localhost/panel-zz.html");

    app.post(format!("{ADMIN}/page/{id}"))
        .acting_as(&owner)
        .json(form(
            "panel-zz",
            json!({ "noindex": false, "nofollow": false, "og_image": "", "desc": [ { "lang": "en" } ] }),
        ))
        .await
        .assert_redirect();
    assert_eq!(seo_rows("page", &id).await, 0);
    app.get("/panel-zz.html")
        .await
        .assert_ok()
        .assert_see("<title>Plain title</title>")
        .assert_dont_see(r#"<meta name="robots""#);
}

/// A canonical address must be a web address, and a refused panel saves nothing of the page; a canonical pointing
/// elsewhere is printed as the page's canonical.
#[laravel::test(app = create)]
async fn a_canonical_must_be_a_web_address(app: Application) {
    root_store().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(form("canon-zz", panel(false, "", "", "javascript:alert(1)")))
        .await
        .assert_invalid(&["seo.desc.en.canonical"]);
    let saved = db::query!("SELECT COUNT(*) FROM gp247_front_page WHERE alias = 'canon-zz'")
        .scalar::<i64>()
        .await
        .expect("count pages");
    assert_eq!(saved, Some(0));

    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(form(
            "canon-zz",
            panel(false, "", "", "https://main-shop.example/original"),
        ))
        .await
        .assert_redirect();
    app.get("/canon-zz.html")
        .await
        .assert_ok()
        .assert_see(r#"<link rel="canonical" href="https://main-shop.example/original">"#);
}

/// Changing the alias of a page keeps its old address alive with a 301, and deleting the page removes its SEO
/// row.
#[laravel::test(app = create)]
async fn renaming_a_page_redirects_its_old_address_and_deleting_it_leaves_no_seo_row(app: Application) {
    root_store().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(form("first-name-zz", panel(false, "Kept title", "", "")))
        .await
        .assert_redirect();
    let id = page_id("first-name-zz").await;
    app.post(format!("{ADMIN}/page/{id}"))
        .acting_as(&owner)
        .json(form("second-name-zz", panel(false, "Kept title", "", "")))
        .await
        .assert_redirect();
    assert_eq!(
        redirect_from("/first-name-zz.html").await,
        Some(("/second-name-zz.html".to_string(), 301, 1, "auto".to_string()))
    );
    app.get("/first-name-zz.html")
        .await
        .assert_moved_permanently()
        .assert_redirect_to("/second-name-zz.html");
    app.get("/second-name-zz.html")
        .await
        .assert_ok()
        .assert_see("<title>Kept title</title>");

    app.post(format!("{ADMIN}/page/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [id.clone()] }))
        .await
        .assert_redirect();
    assert_eq!(seo_rows("page", &id).await, 0);
}

/// Nothing is sent while IndexNow is off. Switching it on creates the store's key, served as a text file at the
/// root of the site; from then on saving a page tells IndexNow its address, and a refusal of the service never
/// breaks the save.
#[laravel::test(app = create)]
async fn indexnow_is_told_the_addresses_of_saved_pages_once_switched_on(app: Application) {
    root_store().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    let http = client::fake().with("api.indexnow.org/*", 403).prevent_stray_requests();
    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(form("quiet-zz", Value::Null))
        .await
        .assert_redirect();
    http.assert_nothing_sent();

    app.post(format!("{ADMIN}/seo_meta/indexnow"))
        .acting_as(&owner)
        .json(json!({ "enabled": true }))
        .await
        .assert_redirect();
    let key = setting_value("seo.indexnow_key").await.expect("a key is created");
    assert!(
        key.len() >= 8 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "{key}"
    );
    app.get(format!("/{key}.txt")).await.assert_ok().assert_see(&key);
    app.get("/not-the-key-0000000000000000.txt").await.assert_status(404);

    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(form("announced-zz", Value::Null))
        .await
        .assert_redirect();
    http.assert_sent(|request| {
        let data = request.data();
        request.url() == "https://api.indexnow.org/indexnow"
            && data["host"] == "localhost"
            && data["key"] == key.as_str()
            && data["keyLocation"] == format!("http://localhost/{key}.txt").as_str()
            && data["urlList"]
                .as_array()
                .is_some_and(|urls| urls.iter().any(|url| url == "http://localhost/announced-zz.html"))
    });

    // A new key replaces the old one: the old key file is gone.
    app.post(format!("{ADMIN}/seo_meta/indexnow"))
        .acting_as(&owner)
        .json(json!({ "enabled": true, "regenerate": true }))
        .await
        .assert_redirect();
    let renewed = setting_value("seo.indexnow_key").await.expect("a key is kept");
    assert_ne!(renewed, key);
    app.get(format!("/{key}.txt")).await.assert_status(404);

    app.post(format!("{ADMIN}/seo_meta/indexnow"))
        .acting_as(&owner)
        .json(json!({ "enabled": false }))
        .await
        .assert_redirect();
    app.get(format!("/{renewed}.txt")).await.assert_status(404);
}
