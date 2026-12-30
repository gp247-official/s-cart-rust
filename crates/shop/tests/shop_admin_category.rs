//! Feature-Test: the Categories screen — an administrator adds categories with a name in every active language and
//! an alias from the first one, a category can never sit under itself or one of its sub-categories, and deleting a
//! category takes it off products while its sub-categories stay.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::admin::{assert_shop_page, create, owner};

const CATEGORIES: &str = "/gp247_admin/category";

/// Texts in the three default languages, each name suffixed by its language.
fn texts(name: &str) -> Value {
    json!({
        "en": { "name": name, "keyword": "", "description": "" },
        "vi": { "name": format!("{name} VI") },
        "ja": { "name": format!("{name} JA") },
    })
}

/// Id of the category with alias `alias`.
async fn id_of(alias: &str) -> Option<String> {
    db::query!("SELECT id FROM gp247_shop_category WHERE alias = {alias}")
        .scalar::<String>()
        .await
        .expect("select category")
}

/// Adds a category named `name` under `parent`.
async fn add(app: &Application, owner: &gp247_core::admin_shell::AdminUser, name: &str, parent: &str) -> TestResponse {
    app.post(CATEGORIES)
        .acting_as(owner)
        .json(json!({ "descriptions": texts(name), "parent": parent, "status": "1", "sort": "0" }))
        .await
}

/// A new category gets its alias from the name of the first language and keeps every language's texts.
#[laravel::test(app = create)]
async fn an_administrator_adds_a_category_named_in_every_language(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    add(&app, &owner, "Men's Shirts", "").await.assert_redirect();

    let id = id_of("men-s-shirts").await.expect("alias from the English name");
    let names = db::query!(
        "SELECT lang || ':' || name FROM gp247_shop_category_description WHERE category_id = {id} ORDER BY lang"
    )
    .select_as::<String>()
    .await
    .unwrap();
    assert_eq!(names, ["en:Men's Shirts", "ja:Men's Shirts JA", "vi:Men's Shirts VI"]);

    let page = app
        .get(format!("{CATEGORIES}?edit={id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::catalog/Categories");
    page.equals("editing.descriptions.vi.name", "Men's Shirts VI")
        .has_count("languages", 3)
        .has_count("parents", 1);
}

/// A language left without a name is refused on that language's field.
#[laravel::test(app = create)]
async fn a_language_without_a_name_is_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(CATEGORIES)
        .acting_as(&owner)
        .json(json!({ "descriptions": { "en": { "name": "Only English" } }, "sort": "0" }))
        .await
        .assert_invalid(&["descriptions.vi.name", "descriptions.ja.name"]);
}

/// A category cannot be moved under itself or one of its descendants, nor under an unknown category.
#[laravel::test(app = create)]
async fn a_category_never_sits_under_itself_or_a_descendant(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    add(&app, &owner, "Top", "").await.assert_redirect();
    let top = id_of("top").await.unwrap();
    add(&app, &owner, "Middle", &top).await.assert_redirect();
    let middle = id_of("middle").await.unwrap();
    add(&app, &owner, "Bottom", &middle).await.assert_redirect();
    let bottom = id_of("bottom").await.unwrap();

    for parent in [top.clone(), bottom.clone()] {
        app.post(format!("{CATEGORIES}/{top}"))
            .acting_as(&owner)
            .json(json!({ "descriptions": texts("Top"), "alias": "top", "parent": parent, "sort": "0" }))
            .await
            .assert_invalid(&["parent"]);
    }
    app.post(format!("{CATEGORIES}/{middle}"))
        .acting_as(&owner)
        .json(json!({ "descriptions": texts("Middle"), "alias": "middle", "parent": "no-such-category", "sort": "0" }))
        .await
        .assert_invalid(&["parent"]);
    app.post(format!("{CATEGORIES}/{bottom}"))
        .acting_as(&owner)
        .json(json!({ "descriptions": texts("Bottom"), "alias": "bottom", "parent": top, "sort": "0" }))
        .await
        .assert_redirect();
}

/// Deleting a category removes its texts and product links; its sub-categories stay.
#[laravel::test(app = create)]
async fn deleting_a_category_takes_it_off_products_and_keeps_sub_categories(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    add(&app, &owner, "Parent", "").await;
    let parent = id_of("parent").await.unwrap();
    add(&app, &owner, "Child", &parent).await;
    db::query!("INSERT INTO gp247_shop_product_category (product_id, category_id) VALUES ('PRD-1', {parent})")
        .insert()
        .await
        .unwrap();

    app.post(format!("{CATEGORIES}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [parent.clone()] }))
        .await
        .assert_redirect();
    assert!(id_of("parent").await.is_none());
    assert!(id_of("child").await.is_some());
    let left = db::query!(
        "SELECT (SELECT count(*) FROM gp247_shop_product_category WHERE category_id = {parent})
              + (SELECT count(*) FROM gp247_shop_category_description WHERE category_id = {parent})"
    )
    .scalar::<i64>()
    .await
    .unwrap();
    assert_eq!(left, Some(0));
}
