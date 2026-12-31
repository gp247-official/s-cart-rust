//! Feature-Test: what is read of the site's content through REST API v2 — what the site is, its banners and its pages.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-CMP-api-public-field-allowlist
// @aidlc-story US-RBAC-api-route-permission
// @aidlc-adr ADR-compat-foundation-api-resource-contract

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use api::{assert_described, assert_refused, body, core, open_admin_api, token};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::admin::{create, use_languages};

const THEIRS: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

/// The answer to `path` of the visitors' API.
async fn read(app: &Application, path: &str) -> Value {
    let answer = app.get(format!("/api/v2/front{path}")).await;
    answer.assert_ok();
    body(&answer)
}

/// Ids of a list.
fn ids(list: &Value) -> Vec<&str> {
    list["data"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|row| row["id"].as_str().expect("id"))
        .collect()
}

/// The root store in English, with two banners shown, one switched off and one of another store; and the same of pages.
async fn content() {
    support::seo::root_store().await;
    use_languages(&["en", "vi"]).await;
    support::admin::ensure_store(THEIRS, "theirs").await;
    db::query!(
        "INSERT INTO gp247_front_banner (id, name, image, html, type, status, sort, click, store_id, created_at) VALUES
         ('B-1', 'Summer', '/data/b1.jpg', '<p>Hi</p><script>x()</script>', 'banner', 1, 2, 9, '1', '2026-12-01 10:00:00'),
         ('B-2', 'Winter', '/data/b2.jpg', NULL, 'popup', 1, 1, 0, '1', NULL),
         ('B-3', 'Old', NULL, NULL, 'banner', 0, 0, 0, '1', NULL),
         ('B-4', 'Theirs', NULL, NULL, 'banner', 1, 0, 0, {THEIRS}, NULL)"
    )
    .insert()
    .await
    .expect("banners");
    db::query!(
        "INSERT INTO gp247_front_page (id, alias, status, store_id) VALUES
         ('P-1', 'about', 1, '1'), ('P-2', 'draft', 0, '1'), ('P-3', 'untold', 1, '1'), ('P-4', 'theirs', 1, {THEIRS})"
    )
    .insert()
    .await
    .expect("pages");
    db::query!(
        "INSERT INTO gp247_front_page_description (page_id, lang, name, content) VALUES
         ('P-1', 'en', 'About us', '<p>We</p><script>x()</script>'), ('P-1', 'vi', 'Giới thiệu', '<p>Ta</p>'),
         ('P-2', 'en', 'Draft', ''), ('P-3', 'vi', 'Chưa dịch', ''), ('P-4', 'en', 'Theirs', '')"
    )
    .insert()
    .await
    .expect("texts");
}

/// An application learns what the site speaks before it asks for anything else.
#[laravel::test(app = create)]
async fn the_site_tells_what_it_offers(app: Application) {
    content().await;
    let meta = read(&app, "/meta").await["data"].clone();
    assert_described(&meta, "Meta");
    assert_eq!(
        (&meta["api_version"], &meta["store_id"], &meta["locale"]),
        (&json!("2"), &json!("1"), &json!("en"))
    );
    assert_eq!(meta["languages"], json!(["en", "vi"]));
    assert_eq!(meta["packages"], json!(["gp247/core", "gp247/front"]));
}

/// Visitors are told the banners and pages the site shows, their HTML cleaned.
#[laravel::test(app = create)]
async fn a_visitor_reads_the_content_the_site_shows(app: Application) {
    content().await;
    let banners = read(&app, "/banner/list?sort=sort").await;
    assert_eq!(ids(&banners), ["B-2", "B-1"]);
    assert!(banners["data"][1].get("click").is_none(), "clicks are for the staff");
    assert_eq!(ids(&read(&app, "/banner/list?filter[type]=popup").await), ["B-2"]);
    assert_eq!(ids(&read(&app, "/banner/list?q=summ").await), ["B-1"]);
    let html = read(&app, "/banner/detail/B-1").await["data"]["html"].clone();
    assert!(
        html.as_str()
            .is_some_and(|html| html.contains("Hi") && !html.contains("script")),
        "{html}"
    );

    let pages = read(&app, "/page/list").await;
    assert_eq!(
        ids(&pages),
        ["P-1"],
        "one that is off, not written in the site's language or of another store is not there"
    );
    assert!(
        pages["data"][0].get("content").is_none(),
        "a list leaves the long text out"
    );
    let page = read(&app, "/page/detail/P-1?lang=vi").await["data"].clone();
    assert_described(&page, "Page");
    assert_eq!(
        (&page["name"], &page["content"]),
        (&json!("Giới thiệu"), &json!("<p>Ta</p>"))
    );
    let page = read(&app, "/page/detail/P-1").await["data"].clone();
    assert!(page["content"].as_str().is_some_and(|text| !text.contains("script")));
    assert_eq!(ids(&read(&app, "/page/list?q=about").await), ["P-1"]);
    for hidden in [
        "/banner/detail/B-3",
        "/banner/detail/B-4",
        "/page/detail/P-2",
        "/page/detail/P-3",
        "/page/detail/P-4",
    ] {
        assert_refused(&app.get(format!("/api/v2/front{hidden}")).await, 404, "not_found");
    }
}

/// The staff is told everything, as it is stored.
#[laravel::test(app = create)]
async fn the_staff_reads_all_content(app: Application) {
    content().await;
    support::admin::admin("amy", Some("administrator")).await;
    support::admin::admin("ben", None).await;
    open_admin_api().await;
    let (amy, ben) = (token(&app, "amy").await, token(&app, "ben").await);
    let banner = app.get(core("/banner/detail/B-1")).token(&amy).await;
    banner.assert_ok();
    let banner = body(&banner)["data"].clone();
    assert_described(&banner, "Banner");
    assert_eq!(banner["click"], 9);
    assert!(banner["html"].as_str().is_some_and(|html| html.contains("script")));
    let pages = app.get(core("/page/list")).token(&amy).await;
    assert!(ids(&body(&pages)).starts_with(&["P-1", "P-2", "P-3"]));
    for path in ["/banner/list", "/page/list", "/page/detail/P-1"] {
        assert_refused(&app.get(core(path)).token(&ben).await, 403, "forbidden");
        assert_refused(&app.get(core(path)).await, 401, "unauthenticated");
    }
}

/// The right to the banners opens the banners and not the pages.
#[laravel::test(app = create)]
async fn the_right_to_one_screen_opens_no_other(app: Application) {
    content().await;
    let clerk = support::admin::admin("clerk", None).await;
    support::admin::grant(&clerk, "GET::gp247_admin/banner").await;
    open_admin_api().await;
    let clerk = token(&app, "clerk").await;
    app.get(core("/banner/list")).token(&clerk).await.assert_ok();
    assert_refused(&app.get(core("/page/list")).token(&clerk).await, 403, "forbidden");
}
