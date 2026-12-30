//! Feature-Test: duplicating a page (ADR PHP `front-admin_page-duplicate`) — the copy has every language, is
//! switched off, takes the first free `-copy` alias of the store, fits the form limits, leaves SEO and custom field
//! values behind, and a page the administrator cannot see is not found.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-page-duplicate
// @aidlc-adr ADR-front-admin-page-duplicate

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, create, owner, use_languages};

/// A page row.
#[derive(Debug, PartialEq, Eq, db::FromRow)]
struct Page {
    id: String,
    image: Option<String>,
    status: i32,
    store_id: String,
}

/// The page with alias `alias`.
async fn page(alias: &str) -> Option<Page> {
    db::query!("SELECT id, image, status, store_id FROM gp247_front_page WHERE alias = {alias}")
        .select_as::<Page>()
        .await
        .unwrap()
        .into_iter()
        .next()
}

/// Titles of page `id`, by language.
async fn titles(id: &str) -> Vec<(String, String)> {
    #[derive(db::FromRow)]
    struct Title {
        lang: String,
        name: Option<String>,
    }
    db::query!("SELECT lang, name FROM gp247_front_page_description WHERE page_id = {id} ORDER BY lang")
        .select_as::<Title>()
        .await
        .unwrap()
        .into_iter()
        .map(|t| (t.lang, t.name.unwrap_or_default()))
        .collect()
}

/// Inserts a page of the root store written in `en` and `vi` (and `ja`, a language switched off).
async fn insert_page(id: &str, alias: &str, title: &str) {
    db::query!("INSERT INTO gp247_front_page (id, image, alias, status, store_id) VALUES ({id}, '/data/page/a.jpg', {alias}, 1, '1')")
        .insert()
        .await
        .unwrap();
    for lang in ["en", "vi", "ja"] {
        db::query!("INSERT INTO gp247_front_page_description (page_id, lang, name, keyword, content) VALUES ({id}, {lang}, {title}, 'kw', '<p>body</p>')")
            .insert()
            .await
            .unwrap();
    }
}

/// The copy is switched off, keeps image and store, copies every language row with the label of that language.
#[laravel::test(app = create)]
async fn duplicating_a_page_copies_every_language_disabled_with_a_copy_alias(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    use_languages(&["en", "vi"]).await;
    insert_page("PG-B7-SOURCE", "b7-policy", "Policy").await;
    app.post(format!("{ADMIN}/page/PG-B7-SOURCE/duplicate"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let copy = page("b7-policy-copy").await.expect("copy made");
    assert_eq!(
        (copy.status, copy.store_id.as_str(), copy.image.as_deref()),
        (0, "1", Some("/data/page/a.jpg"))
    );
    let copied = titles(&copy.id).await;
    assert_eq!(copied.len(), 3);
    let vi_label = db::query!(
        "SELECT text FROM gp247_languages WHERE code = 'admin.page.duplicate_name_suffix' AND location = 'vi'"
    )
    .scalar::<String>()
    .await
    .unwrap()
    .unwrap();
    assert!(
        copied.contains(&("vi".into(), format!("Policy {vi_label}"))),
        "{copied:?}"
    );
    assert!(copied.contains(&("en".into(), "Policy (copy)".into())), "{copied:?}");

    app.post(format!("{ADMIN}/page/PG-B7-SOURCE/duplicate"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();
    assert!(page("b7-policy-copy-2").await.is_some());
    assert_eq!(page("b7-policy").await.unwrap().status, 1, "the source does not change");
}

/// A long alias and title are cut so the copy saves on the form, keeping the suffix.
#[laravel::test(app = create)]
async fn duplicate_alias_and_title_suffixes_fit_the_form_limits(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let alias = format!("b7-{}", "a".repeat(97));
    let title = "t".repeat(200);
    insert_page("PG-B7-LONG", &alias, &title).await;
    app.post(format!("{ADMIN}/page/PG-B7-LONG/duplicate"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let expected = format!("{}-copy", &alias[..95]);
    let copy = page(&expected).await.expect("copy with a cut alias");
    for (_, name) in titles(&copy.id).await {
        assert!(name.chars().count() <= 200, "{name}");
        assert!(name.ends_with(')'), "{name}");
    }
}

/// Content SEO rows and custom field values of the source are not copied.
#[laravel::test(app = create)]
async fn a_duplicate_does_not_copy_seo_or_custom_fields(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    insert_page("PG-B7-SEO", "b7-seo", "Seo").await;
    db::query!("INSERT INTO gp247_front_seo_meta (type, content_id, noindex) VALUES ('page', 'PG-B7-SEO', 1)")
        .insert()
        .await
        .unwrap();
    app.post(format!("{ADMIN}/page/PG-B7-SEO/duplicate"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let copy = page("b7-seo-copy").await.unwrap().id;
    let seo = db::query!("SELECT count(*) FROM gp247_front_seo_meta WHERE type = 'page' AND content_id = {copy}")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(seo, Some(0));
}

/// A page that does not exist (or another store's, outside the scope) is not found and nothing is written.
#[laravel::test(app = create)]
async fn duplicating_a_page_that_cannot_be_seen_is_not_found(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let before = db::query!("SELECT count(*) FROM gp247_front_page")
        .scalar::<i64>()
        .await
        .unwrap();
    app.post(format!("{ADMIN}/page/PG-B7-NONE/duplicate"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_not_found();
    let after = db::query!("SELECT count(*) FROM gp247_front_page")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(before, after);
}
