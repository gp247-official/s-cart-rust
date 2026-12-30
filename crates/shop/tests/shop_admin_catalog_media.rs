//! Feature-Test: pictures uploaded in the media library can be used by catalog records as they are.
// @aidlc-unit shop-admin
// @aidlc-story US-UI-004
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-002
// @aidlc-adr ADR-admin-shell-media-manager

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::{SAMPLE_PNG, assert_test_database};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::admin::{create, owner};
use support::catalog::{ROOT, category, form, id_of, with};

const ADMIN: &str = "/gp247_admin";

/// Uploads a picture to `category` and returns its address.
async fn upload(app: &Application, owner: &AdminUser, category: &str) -> String {
    let response = app
        .post(format!("{ADMIN}/uploads/file"))
        .acting_as(owner)
        .header("accept", "application/json")
        .form([("category", category)])
        .attach("file", Attachment::from_data(SAMPLE_PNG.to_vec(), "Việt.png"))
        .await;
    response.assert_created();
    let answer: Value = serde_json::from_str(&response.text()).expect("JSON");
    answer["file"]["url"].as_str().expect("address").to_owned()
}

/// A product takes uploaded pictures as its main picture and as further ones.
#[laravel::test(app = create)]
async fn uploaded_pictures_are_saved_with_a_product(app: Application) {
    assert_test_database().await;
    let _disk = storage::fake("media").unwrap();
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let main = upload(&app, &owner, "product").await;
    let further = upload(&app, &owner, "product").await;
    assert!(
        main.starts_with("/data/product/viet-") && main != further,
        "{main} {further}"
    );
    app.post(format!("{ADMIN}/product"))
        .acting_as(&owner)
        .json(with(
            form("PIC-1", &shirts),
            json!({ "image": main, "images": [further] }),
        ))
        .await
        .assert_redirect();
    let id = id_of("PIC-1").await.expect("product saved");
    let saved = db::query!("SELECT image FROM gp247_shop_product WHERE id = {id}")
        .scalar::<String>()
        .await
        .unwrap();
    let saved_further = db::query!("SELECT image FROM gp247_shop_product_image WHERE product_id = {id}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!((saved, saved_further), (Some(main), Some(further)));
}

/// The shop adds its folders to the library, and a picture uploaded to one is saved with a brand.
#[laravel::test(app = create)]
async fn a_picture_uploaded_for_a_brand_is_saved_with_it(app: Application) {
    assert_test_database().await;
    let disk = storage::fake("media").unwrap();
    let owner = owner().await;
    let image = upload(&app, &owner, "brand").await;
    disk.assert_exists(image.trim_start_matches("/data/")).await;

    app.post(format!("{ADMIN}/brand"))
        .acting_as(&owner)
        .json(json!({ "name": "Việt", "image": image, "sort": "0", "status": "1" }))
        .await
        .assert_redirect();
    let saved = db::query!("SELECT image FROM gp247_shop_brand WHERE name = 'Việt'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(saved, Some(image));
}

/// Every folder of the shop is offered by the library.
#[laravel::test(app = create)]
async fn the_library_offers_the_folders_of_the_shop(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let page = app
        .get(format!("{ADMIN}/uploads"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    let categories = page.prop("categories").and_then(Value::as_array).cloned().unwrap();
    let keys: Vec<&str> = categories.iter().filter_map(|c| c["key"].as_str()).collect();
    for key in [
        "banner", "page", "product", "category", "brand", "supplier", "customer", "file",
    ] {
        assert!(keys.contains(&key), "{key} in {keys:?}");
    }
}
