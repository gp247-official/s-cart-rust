//! Feature-Test: the Pages screen — a page is saved with one title per active language and an alias slugged like
//! PHP, a missing title in a language is refused on that language, and deleting a page removes its descriptions
//! and its content SEO rows.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-002
// @aidlc-story US-FADM-store-content-assignment

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, assert_front_page, create, owner, use_languages};

/// A description row.
#[derive(Debug, PartialEq, Eq, db::FromRow)]
struct Row {
    lang: String,
    name: Option<String>,
    content: Option<String>,
}

/// Id of the page with alias `alias`.
async fn page_id(alias: &str) -> Option<String> {
    db::query!("SELECT id FROM gp247_front_page WHERE alias = {alias}")
        .scalar::<String>()
        .await
        .unwrap()
}

/// Descriptions of page `id`, by language.
async fn descriptions(id: &str) -> Vec<Row> {
    db::query!("SELECT lang, name, content FROM gp247_front_page_description WHERE page_id = {id} ORDER BY lang")
        .select_as::<Row>()
        .await
        .unwrap()
}

/// The form of a page written in English and Vietnamese.
fn form(alias: &str) -> serde_json::Value {
    json!({
        "alias": alias, "image": "/data/page/about.jpg", "status": "1",
        "descriptions": [
            { "lang": "en", "name": " About us ", "keyword": "about", "description": "Who we are", "content": "<h1>Hello</h1>" },
            { "lang": "vi", "name": "Giới thiệu", "content": "<p>Xin chào</p>" }
        ]
    })
}

/// A page gets one description per active language, keeps the HTML and opens with every language.
#[laravel::test(app = create)]
async fn a_page_is_saved_with_one_description_per_active_language(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    use_languages(&["en", "vi"]).await;
    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(form("b7-about"))
        .await
        .assert_redirect();
    let id = page_id("b7-about").await.expect("page saved");
    let rows = descriptions(&id).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name.as_deref(), Some("About us"));
    assert_eq!(rows[0].content.as_deref(), Some("<h1>Hello</h1>"));
    assert_eq!(rows[1].name.as_deref(), Some("Giới thiệu"));

    app.post(format!("{ADMIN}/page/{id}"))
        .acting_as(&owner)
        .json(json!({
            "alias": "b7-about", "status": "0",
            "descriptions": [ { "lang": "en", "name": "About" }, { "lang": "vi", "name": "Về chúng tôi" } ]
        }))
        .await
        .assert_redirect();
    let rows = descriptions(&id).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].name.as_deref(), Some("Về chúng tôi"));

    let page = app
        .get(format!("{ADMIN}/page?edit={id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&page, "front::page/Index");
    page.has_count("editing.descriptions", 2)
        .has_count("languages", 2)
        .equals("editing.status", 0);
}

/// The alias is slugged like PHP: Vietnamese letters folded, punctuation runs turned into one dash.
#[laravel::test(app = create)]
async fn a_page_alias_is_normalised_like_php(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    use_languages(&["en", "vi"]).await;
    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(form("B7 Chính sách & Đổi trả!"))
        .await
        .assert_redirect();
    assert!(page_id("b7-chinh-sach-doi-tra-").await.is_some());
}

/// A title missing in one active language is refused on that language's field; nothing is written.
#[laravel::test(app = create)]
async fn a_page_without_a_title_in_an_active_language_is_rejected(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    use_languages(&["en", "vi"]).await;
    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(json!({ "alias": "b7-half", "descriptions": [ { "lang": "en", "name": "Half" } ] }))
        .await
        .assert_invalid(&["descriptions.vi.name"]);
    assert!(page_id("b7-half").await.is_none());
}

/// Deleting a page removes its descriptions and its content SEO meta (all languages).
#[laravel::test(app = create)]
async fn deleting_a_page_removes_its_descriptions_and_content_seo(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    use_languages(&["en", "vi"]).await;
    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(form("b7-gone"))
        .await
        .assert_redirect();
    let id = page_id("b7-gone").await.unwrap();
    let meta = db::query!("INSERT INTO gp247_front_seo_meta (type, content_id) VALUES ('page', {id}) RETURNING id")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap();
    db::query!("INSERT INTO gp247_front_seo_meta_description (seo_meta_id, lang, title) VALUES ({meta}, 'en', 'SEO')")
        .insert()
        .await
        .unwrap();
    app.post(format!("{ADMIN}/page/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [id.clone()] }))
        .await
        .assert_redirect();
    assert!(page_id("b7-gone").await.is_none());
    assert!(descriptions(&id).await.is_empty());
    let left = db::query!("SELECT count(*) FROM gp247_front_seo_meta_description WHERE seo_meta_id = {meta}")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(left, Some(0));
}

/// The search box keeps the pages whose alias contains the keyword; a keyword nothing contains leaves the list empty.
#[laravel::test(app = create)]
async fn the_page_list_finds_pages_by_alias(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    use_languages(&["en", "vi"]).await;
    for alias in ["zq-about", "zq-contact"] {
        app.post(format!("{ADMIN}/page"))
            .acting_as(&owner)
            .json(form(alias))
            .await
            .assert_redirect();
    }
    for (keyword, count) in [("about", 1), ("zq-", 2), ("nothing-like-it", 0)] {
        app.get(format!("{ADMIN}/page?q={keyword}"))
            .acting_as(&owner)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("rows.total", count);
    }
}

/// A page keeps the picture it already has, even one outside the media folder; another picture must follow the rule.
#[laravel::test(app = create)]
async fn a_page_keeps_the_picture_it_already_has(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    let picture = "/vendor/front/images/about.jpg";
    db::query!("INSERT INTO gp247_front_page (id, image, alias, status, store_id) VALUES ('b7-kept', {picture}, 'b7-kept', 1, '1')")
        .insert()
        .await
        .unwrap();
    let save = |image: &str| json!({ "alias": "b7-kept", "image": image, "status": "1", "descriptions": [ { "lang": "en", "name": "Kept" } ] });
    app.post(format!("{ADMIN}/page/b7-kept"))
        .acting_as(&owner)
        .json(save(picture))
        .await
        .assert_redirect();
    assert_eq!(descriptions("b7-kept").await[0].name.as_deref(), Some("Kept"));
    app.post(format!("{ADMIN}/page/b7-kept"))
        .acting_as(&owner)
        .json(save("/vendor/front/images/other.jpg"))
        .await
        .assert_invalid(&["image"]);
    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(json!({ "alias": "b7-new", "image": picture, "descriptions": [ { "lang": "en", "name": "New" } ] }))
        .await
        .assert_invalid(&["image"]);
}
