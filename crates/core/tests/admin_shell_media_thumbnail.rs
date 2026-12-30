//! Feature-Test: the grid shows small copies of pictures, which follow their picture and never stop an upload.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-media-manager

mod support;

use gp247_core::admin_shell::infrastructure::media_jobs::MakeThumbnail;
use image::ImageFormat;
use laravel::testing::prelude::*;
use serde_json::json;
use support::media::{change, file_of, listing, manager, on_disk, picture, upload};

/// After an upload the listing shows a small copy, which moves and goes away with its picture.
#[laravel::test(app = support::create)]
async fn a_small_copy_follows_its_picture(app: Application) {
    let (admin, disk) = manager().await;
    let response = upload(
        &app,
        &admin,
        &[("category", "content")],
        "wide.jpg",
        picture(1600, 800, ImageFormat::Jpeg),
    )
    .await;
    response.assert_created();
    let shown = listing(&app, &admin, "category=content").await;
    let first = on_disk(&shown["listing"]["files"][0]["thumb"]);
    let small = image::load_from_memory(&disk.get(&first).await.unwrap()).unwrap();
    assert_eq!((small.width(), small.height()), (320, 160));
    assert_eq!(
        shown["listing"]["folders"],
        json!([]),
        "the folder of small copies stays hidden"
    );

    let name = file_of(&response)["name"].clone();
    let renamed = change(
        &app,
        &admin,
        "file/rename",
        json!({ "category": "content", "name": name, "new_name": "cover" }),
    )
    .await;
    let shown = listing(&app, &admin, "category=content").await;
    let second = on_disk(&shown["listing"]["files"][0]["thumb"]);
    disk.assert_missing(&first).await;
    disk.assert_exists(&second).await;

    let name = file_of(&renamed)["name"].clone();
    change(
        &app,
        &admin,
        "file/delete",
        json!({ "category": "content", "name": name }),
    )
    .await
    .assert_ok();
    disk.assert_missing(&second).await;
}

/// A picture that cannot be read, or is gone by the time the worker gets to it, ends the job quietly.
#[laravel::test(app = support::create)]
async fn a_picture_that_cannot_be_read_gets_no_small_copy(_app: Application) {
    let (_admin, disk) = manager().await;
    let mut broken = picture(600, 600, ImageFormat::Png);
    broken.truncate(200);
    disk.put("content/broken.png", broken).await.unwrap();
    for path in ["content/broken.png", "content/gone.png"] {
        MakeThumbnail { path: path.into() }
            .dispatch()
            .await
            .expect("the job ends");
        disk.assert_missing(&format!("content/thumbs/{}.jpg", path.trim_start_matches("content/")))
            .await;
    }
}
