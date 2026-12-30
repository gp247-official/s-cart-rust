//! Feature-Test: images of front content belong to the store of the record (user constraint 2026-12-08,
//! ADR-front-admin-store-partitioned-media-paths) — a file of another store's folder, a traversal or a web address
//! is refused, root content cannot use a store's folder, and a file of the right folder is saved.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-002
// @aidlc-story US-UI-004
// @aidlc-story US-admin-lfm-working-dir
// @aidlc-adr ADR-front-admin-store-partitioned-media-paths

mod support;

use gp247_core::kernel::StoreId;
use gp247_core::testing::{SAMPLE_PNG, assert_test_database};
use gp247_front::front_admin::application::banners;
use gp247_front::front_admin::domain::problems::FieldRule;
use laravel::db;
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, OTHER_STORE, create, ensure_store, owner, use_languages};

/// A banner of the root store with image `image`.
fn banner(image: &str) -> serde_json::Value {
    json!({ "name": "B7 Media", "image": image, "target": "_self", "sort": "0", "status": "1" })
}

/// A store administrator's banner pointing at another store's folder is refused on the image field.
#[laravel::test(app = create)]
async fn an_image_from_another_store_folder_is_rejected(app: Application) {
    assert_test_database().await;
    let _ = (&app, owner().await);
    ensure_store(OTHER_STORE, "b7-other").await;
    let other = StoreId::parse(OTHER_STORE).unwrap();
    let foreign = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";
    let refused = banners::create(
        &other,
        &banners::BannerInput {
            name: "B7 Media".into(),
            image: format!("/data/banner/{foreign}/x.png"),
            target: "_self".into(),
            sort: "0".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(
        refused
            .iter()
            .any(|p| p.field == "image" && p.rule == FieldRule::OtherStoreFile),
        "{refused:?}"
    );
    let own = banners::create(
        &other,
        &banners::BannerInput {
            name: "B7 Media own".into(),
            image: format!("/data/banner/{OTHER_STORE}/x.png"),
            target: "_self".into(),
            sort: "0".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(own.is_ok(), "{own:?}");
}

/// A traversal or a web address is not a media path.
#[laravel::test(app = create)]
async fn a_traversal_or_external_image_path_is_rejected(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    for image in [
        "/data/banner/../../.env",
        "https://cdn.example/a.png",
        "javascript:alert(1)",
        "/etc/passwd",
        "/data/banner/1/%2e%2e/x.png",
    ] {
        app.post(format!("{ADMIN}/banner"))
            .acting_as(&owner)
            .json(banner(image))
            .await
            .assert_invalid(&["image"]);
    }
}

/// Root content cannot use the folder of a store.
#[laravel::test(app = create)]
async fn root_content_cannot_use_a_store_subfolder(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(format!("{ADMIN}/banner"))
        .acting_as(&owner)
        .json(banner(&format!("/data/banner/{OTHER_STORE}/x.png")))
        .await
        .assert_invalid(&["image"]);
}

/// An image of the store's folder is saved, normalized.
#[laravel::test(app = create)]
async fn an_image_in_the_store_folder_is_saved(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(format!("{ADMIN}/banner"))
        .acting_as(&owner)
        .json(banner(" data/banner/summer.png "))
        .await
        .assert_redirect();
    let image = db::query!("SELECT image FROM gp247_front_banner WHERE name = 'B7 Media'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(image.as_deref(), Some("/data/banner/summer.png"));
}

/// Uploads a picture to `category` for a record of `store` and returns its address.
async fn upload(app: &Application, owner: &gp247_core::admin_shell::AdminUser, category: &str, store: &str) -> String {
    let response = app
        .post(format!("{ADMIN}/uploads/file"))
        .acting_as(owner)
        .header("accept", "application/json")
        .form([("category", category), ("store", store)])
        .attach("file", Attachment::from_data(SAMPLE_PNG.to_vec(), "Summer sale.png"))
        .await;
    response.assert_created();
    let answer: serde_json::Value = serde_json::from_str(&response.text()).expect("JSON");
    answer["file"]["url"].as_str().expect("address").to_owned()
}

/// A picture uploaded from the form of a banner or a page is accepted by that form as it is.
#[laravel::test(app = create)]
async fn an_uploaded_picture_can_be_used_by_a_banner_and_a_page(app: Application) {
    assert_test_database().await;
    let _disk = storage::fake("media").unwrap();
    let owner = owner().await;
    use_languages(&["en"]).await;
    let for_banner = upload(&app, &owner, "banner", "").await;
    assert!(for_banner.starts_with("/data/banner/summer-sale-"), "{for_banner}");
    app.post(format!("{ADMIN}/banner"))
        .acting_as(&owner)
        .json(banner(&for_banner))
        .await
        .assert_redirect();
    let for_page = upload(&app, &owner, "page", "1").await;
    app.post(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .json(json!({
            "alias": "with-picture", "image": for_page, "status": "1",
            "descriptions": [ { "lang": "en", "name": "Media" } ]
        }))
        .await
        .assert_redirect();
    let of_banner = db::query!("SELECT image FROM gp247_front_banner WHERE name = 'B7 Media'")
        .scalar::<String>()
        .await
        .unwrap();
    let of_page = db::query!("SELECT image FROM gp247_front_page WHERE alias = 'with-picture'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!((of_banner, of_page), (Some(for_banner), Some(for_page)));
}

/// A picture uploaded for a store fits records of that store and no other.
#[laravel::test(app = create)]
async fn a_picture_uploaded_for_a_store_only_fits_that_store(app: Application) {
    assert_test_database().await;
    let _disk = storage::fake("media").unwrap();
    let owner = owner().await;
    ensure_store(OTHER_STORE, "b7-other").await;
    let image = upload(&app, &owner, "banner", OTHER_STORE).await;
    let other = StoreId::parse(OTHER_STORE).unwrap();
    let input = banners::BannerInput {
        name: "Store picture".into(),
        image,
        target: "_self".into(),
        sort: "0".into(),
        ..Default::default()
    };
    assert!(banners::create(&other, &input).await.unwrap().is_ok());
    let refused = banners::create(&StoreId::root(), &input).await.unwrap().unwrap_err();
    assert!(
        refused.iter().any(|p| p.rule == FieldRule::OtherStoreFile),
        "{refused:?}"
    );
}
