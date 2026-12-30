//! Feature-Test: the Banners and Banner types screens — an administrator adds, edits and deletes banners of the
//! store, a banner type must be one of the same store, banner type codes are slugged and unique, and the list
//! sorts and searches only the columns it allows.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-store-content-assignment
// @aidlc-story US-FADM-store-single-owner

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, OTHER_STORE, assert_front_page, create, ensure_store, owner};

/// Banner row as stored.
#[derive(Debug, PartialEq, Eq, db::FromRow)]
struct Stored {
    id: String,
    image: Option<String>,
    url: Option<String>,
    target: Option<String>,
    html: Option<String>,
    status: i16,
    sort: i32,
    kind: String,
    store_id: String,
}

/// The banner titled `name`.
async fn stored(name: &str) -> Option<Stored> {
    db::query!(r#"SELECT id, image, url, target, html, status, sort, "type" AS kind, store_id FROM gp247_front_banner WHERE name = {name}"#)
        .select_as::<Stored>()
        .await
        .expect("select banner")
        .into_iter()
        .next()
}

/// A banner type `code` of `store`.
async fn insert_type(code: &str, store: &str) {
    db::query!("INSERT INTO gp247_front_banner_type (code, name, store_id) VALUES ({code}, {code}, {store})")
        .insert()
        .await
        .expect("insert banner type");
}

/// A new banner belongs to the store, keeps its HTML and opens on the list; editing and deleting work.
#[laravel::test(app = create)]
async fn an_administrator_creates_edits_and_deletes_a_banner_of_the_store(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    insert_type("b7-slider", "1").await;
    app.post(format!("{ADMIN}/banner"))
        .acting_as(&owner)
        .json(json!({
            "name": " B7 Summer sale ", "image": "/data/banner/summer.jpg", "url": "/sale", "type": "b7-slider",
            "target": "_blank", "sort": "2", "html": "<p>Up to <b>50%</b></p>", "status": "1"
        }))
        .await
        .assert_redirect();
    let banner = stored("B7 Summer sale").await.expect("banner saved");
    assert!(banner.id.starts_with("BN-"), "{}", banner.id);
    assert_eq!(banner.store_id, "1");
    assert_eq!(banner.kind, "b7-slider");
    assert_eq!(banner.html.as_deref(), Some("<p>Up to <b>50%</b></p>"));
    assert_eq!(
        (banner.sort, banner.status, banner.target.as_deref()),
        (2, 1, Some("_blank"))
    );

    let page = app
        .get(format!("{ADMIN}/banner?edit={}", banner.id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&page, "front::banner/Index");
    page.equals("editing.type", "b7-slider")
        .equals("imageFolder", "/data/banner");
    let types = serde_json::to_string(&page.page().props["types"]).unwrap();
    assert!(types.contains("b7-slider"), "{types}");

    app.post(format!("{ADMIN}/banner/{}", banner.id))
        .acting_as(&owner)
        .json(json!({ "name": "B7 Summer sale", "image": "", "url": "", "type": "", "target": "_self", "sort": "5", "status": "0" }))
        .await
        .assert_redirect();
    let banner = stored("B7 Summer sale").await.unwrap();
    assert_eq!(
        (
            banner.sort,
            banner.status,
            banner.kind.as_str(),
            banner.image.as_deref()
        ),
        (5, 0, "", Some(""))
    );

    app.post(format!("{ADMIN}/banner/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [banner.id] }))
        .await
        .assert_redirect();
    assert!(stored("B7 Summer sale").await.is_none());
}

/// A banner of a new site uses a picture shipped with the release, outside the media folder: it can be renamed, linked
/// and switched off with that picture, while no other file outside the media folder is accepted.
#[laravel::test(app = create)]
async fn a_banner_keeps_the_picture_it_came_with(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shipped = "/vendor/front/images/banner/front-hero-1.jpg";
    db::query!("INSERT INTO gp247_front_banner (id, name, image, type, status, store_id) VALUES ('BN-SHIPPED', 'Shipped', {shipped}, 'banner', 1, '1')")
        .insert()
        .await
        .expect("banner");
    let form = |image: &str| json!({ "name": "Renamed", "image": image, "url": "/sale", "type": "", "target": "_self", "sort": "1", "status": "0" });
    app.post(format!("{ADMIN}/banner/BN-SHIPPED"))
        .acting_as(&owner)
        .json(form("/vendor/front/images/banner/front-hero-2.jpg"))
        .await
        .assert_invalid(&["image"]);
    app.post(format!("{ADMIN}/banner/BN-SHIPPED"))
        .acting_as(&owner)
        .json(form(shipped))
        .await
        .assert_redirect();
    let banner = stored("Renamed").await.expect("banner saved");
    assert_eq!(
        (banner.image.as_deref(), banner.url.as_deref(), banner.status),
        (Some(shipped), Some("/sale"), 0)
    );
    app.post(format!("{ADMIN}/banner"))
        .acting_as(&owner)
        .json(form(shipped))
        .await
        .assert_invalid(&["image"]);
}

/// Missing title, bad target and sort, and a banner type of another store are refused field by field.
#[laravel::test(app = create)]
async fn a_banner_rejects_a_banner_type_of_another_store(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    ensure_store(OTHER_STORE, "b7-other").await;
    insert_type("b7-elsewhere", OTHER_STORE).await;
    app.post(format!("{ADMIN}/banner"))
        .acting_as(&owner)
        .json(json!({ "name": "", "type": "b7-elsewhere", "target": "_top", "sort": "-1" }))
        .await
        .assert_invalid(&["name", "type", "target", "sort"]);
    let page = app
        .get(format!("{ADMIN}/banner"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    let types = serde_json::to_string(&page.page().props["types"]).unwrap();
    assert!(!types.contains("b7-elsewhere"), "{types}");
}

/// Codes are slugged like PHP, cut to the 20 characters a banner can hold, and unique within a store:
/// another store may use the same code.
#[laravel::test(app = create)]
async fn banner_type_codes_are_normalised_and_unique_within_a_store(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    ensure_store(OTHER_STORE, "b7-other").await;
    insert_type("b7-taken", OTHER_STORE).await;
    app.post(format!("{ADMIN}/banner_type"))
        .acting_as(&owner)
        .json(json!({ "code": " B7 Quảng Cáo ", "name": "Ads" }))
        .await
        .assert_redirect();
    let code = db::query!("SELECT code FROM gp247_front_banner_type WHERE name = 'Ads' AND store_id = '1'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(code.as_deref(), Some("b7-quang-cao"));
    app.post(format!("{ADMIN}/banner_type"))
        .acting_as(&owner)
        .json(json!({ "code": "B7 TAKEN", "name": "Shared" }))
        .await
        .assert_redirect();
    app.post(format!("{ADMIN}/banner_type"))
        .acting_as(&owner)
        .json(json!({ "code": "b7-taken", "name": "Dup" }))
        .await
        .assert_invalid(&["code"]);
    let owners = db::query!("SELECT store_id FROM gp247_front_banner_type WHERE code = 'b7-taken' ORDER BY store_id")
        .select_as::<String>()
        .await
        .unwrap();
    assert_eq!(owners, ["1", OTHER_STORE]);
    app.post(format!("{ADMIN}/banner_type"))
        .acting_as(&owner)
        .json(json!({ "code": "b7-this-code-is-far-too-long", "name": "Long" }))
        .await
        .assert_invalid(&["code"]);
    let page = app
        .get(format!("{ADMIN}/banner_type?q=b7-quang"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&page, "front::banner_type/Index");
    page.has_count("rows.data", 1);
}

/// A bulk delete only removes rows the administrator's list can show and reports how many went.
#[laravel::test(app = create)]
async fn deleting_banners_in_bulk_skips_rows_that_do_not_exist(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    for name in ["B7 One", "B7 Two"] {
        app.post(format!("{ADMIN}/banner"))
            .acting_as(&owner)
            .json(json!({ "name": name, "target": "_self", "sort": "0", "status": "1" }))
            .await
            .assert_redirect();
    }
    let one = stored("B7 One").await.unwrap().id;
    app.post(format!("{ADMIN}/banner/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [one, "BN-NOPE"] }))
        .await
        .assert_redirect();
    assert!(stored("B7 One").await.is_none());
    assert!(stored("B7 Two").await.is_some());
}

/// An unknown sort column falls back to the default order and the keyword searches titles only.
#[laravel::test(app = create)]
async fn the_banner_list_sorts_and_searches_only_allowed_columns(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    for (name, url) in [("B7 Alpha", "/zz-target"), ("B7 Beta", "/other")] {
        app.post(format!("{ADMIN}/banner"))
            .acting_as(&owner)
            .json(json!({ "name": name, "url": url, "target": "_self", "sort": "0", "status": "1" }))
            .await
            .assert_redirect();
    }
    app.get(format!("{ADMIN}/banner?sort=html;drop&dir=sideways"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("list.sort", "sort")
        .equals("list.dir", "asc");
    app.get(format!("{ADMIN}/banner?q=zz-target"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("rows.data", 0);
    app.get(format!("{ADMIN}/banner?q=B7%20Alpha"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("rows.data", 1);
}

/// Banner types list newest first by their numeric id, even past nine rows, and a banner link cannot run a script.
#[laravel::test(app = create)]
async fn banner_types_sort_by_number_and_banner_links_refuse_scripts(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    for n in 0..11 {
        let code = format!("b7-sort-{n:02}");
        insert_type(&code, "1").await;
    }
    let page = app
        .get(format!("{ADMIN}/banner_type?q=b7-sort"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("rows.data.0.code", "b7-sort-10");
    app.post(format!("{ADMIN}/banner"))
        .acting_as(&owner)
        .json(json!({ "name": "B7 Script", "url": " JavaScript:alert(1)", "target": "_self", "sort": "0" }))
        .await
        .assert_invalid(&["url"]);
}
