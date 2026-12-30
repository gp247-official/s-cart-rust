//! Feature-Test: finding, renaming and deleting files and folders of the media library, without a way out of it.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-media-manager

mod support;

use laravel::testing::prelude::*;
use serde_json::json;
use support::media::{UPLOADS, change, file_of, listing, manager, names, on_disk, png, uploaded};

/// A folder can be created, filled, and deleted only once it is empty.
#[laravel::test(app = support::create)]
async fn a_folder_is_created_filled_and_deleted_once_empty(app: Application) {
    let (admin, disk) = manager().await;
    let made = change(
        &app,
        &admin,
        "folder",
        json!({ "category": "content", "name": "Khuyến mãi hè" }),
    )
    .await;
    made.assert_created();
    assert!(made.text().contains("khuyen-mai-he"), "{}", made.text());
    change(
        &app,
        &admin,
        "folder",
        json!({ "category": "content", "name": "khuyen mai he" }),
    )
    .await
    .assert_invalid(&["name"]);

    let fields = [("category", "content"), ("folder", "khuyen-mai-he")];
    let file = uploaded(&app, &admin, &fields, "a.png").await;
    assert!(
        file["url"]
            .as_str()
            .unwrap()
            .starts_with("/data/content/khuyen-mai-he/a-")
    );
    let top = listing(&app, &admin, "category=content").await;
    assert_eq!(top["listing"]["folders"], json!(["khuyen-mai-he"]));
    assert_eq!(top["listing"]["total"], 0);

    let folder = json!({ "category": "content", "name": "khuyen-mai-he" });
    change(&app, &admin, "folder/delete", folder.clone())
        .await
        .assert_invalid(&["name"]);
    disk.assert_exists(&on_disk(&file["url"])).await;

    let name = file["name"].as_str().unwrap();
    change(
        &app,
        &admin,
        "file/delete",
        json!({ "category": "content", "folder": "khuyen-mai-he", "name": name }),
    )
    .await
    .assert_ok();
    disk.assert_missing(&on_disk(&file["url"])).await;
    change(&app, &admin, "folder/delete", folder.clone()).await.assert_ok();
    change(&app, &admin, "folder/delete", folder).await.assert_not_found();
}

/// A folder is not deleted while another folder is in it.
#[laravel::test(app = support::create)]
async fn a_folder_holding_a_folder_is_kept(app: Application) {
    let (admin, _disk) = manager().await;
    for fields in [
        json!({ "category": "content", "name": "a" }),
        json!({ "category": "content", "folder": "a", "name": "b" }),
    ] {
        change(&app, &admin, "folder", fields).await.assert_created();
    }
    change(
        &app,
        &admin,
        "folder/delete",
        json!({ "category": "content", "name": "a" }),
    )
    .await
    .assert_invalid(&["name"]);
}

/// A renamed file keeps its type and gets a clean name; the old address is gone.
#[laravel::test(app = support::create)]
async fn a_renamed_file_keeps_its_type(app: Application) {
    let (admin, disk) = manager().await;
    let file = uploaded(&app, &admin, &[("category", "content")], "old.png").await;
    let renamed = change(
        &app,
        &admin,
        "file/rename",
        json!({ "category": "content", "name": file["name"], "new_name": "Ảnh bìa.php" }),
    )
    .await;
    renamed.assert_ok();
    let new = file_of(&renamed);
    let name = new["name"].as_str().unwrap();
    assert!(name.starts_with("anh-bia-php-") && name.ends_with(".png"), "{name}");
    disk.assert_exists(&on_disk(&new["url"])).await;
    disk.assert_missing(&on_disk(&file["url"])).await;
    change(
        &app,
        &admin,
        "file/rename",
        json!({ "category": "content", "name": name, "new_name": "  " }),
    )
    .await
    .assert_invalid(&["new_name"]);
    change(
        &app,
        &admin,
        "file/rename",
        json!({ "category": "content", "name": file["name"], "new_name": "x" }),
    )
    .await
    .assert_not_found();
}

/// A file copied by hand under a name records refuse is shown without an address, and usable once renamed.
#[laravel::test(app = support::create)]
async fn a_file_copied_by_hand_becomes_usable_when_renamed(app: Application) {
    let (admin, disk) = manager().await;
    disk.put("content/Ảnh cũ (1).png", png()).await.unwrap();
    disk.put("content/.hidden.png", png()).await.unwrap();
    let shown = listing(&app, &admin, "category=content").await;
    assert_eq!(names(&shown), ["Ảnh cũ (1).png"]);
    assert!(shown["listing"]["files"][0]["url"].is_null());
    let renamed = change(
        &app,
        &admin,
        "file/rename",
        json!({ "category": "content", "name": "Ảnh cũ (1).png", "new_name": "Ảnh cũ" }),
    )
    .await;
    renamed.assert_ok();
    assert!(
        file_of(&renamed)["url"]
            .as_str()
            .unwrap()
            .starts_with("/data/content/anh-cu-")
    );
}

/// Files are found by a part of their name and shown page by page, newest first.
#[laravel::test(app = support::create)]
async fn files_are_searched_and_paged(app: Application) {
    let (admin, disk) = manager().await;
    for index in 0..50 {
        disk.put(&format!("content/photo-{index:02}.png"), png()).await.unwrap();
    }
    disk.put("content/logo.png", png()).await.unwrap();
    // The one written last is made the oldest, so that neither the name nor the order of writing explains the result.
    let logo = disk.path("content/logo.png").unwrap().expect("a local file");
    std::fs::File::options()
        .write(true)
        .open(logo)
        .and_then(|file| file.set_modified(std::time::UNIX_EPOCH))
        .expect("change the time of a file");
    let first = listing(&app, &admin, "category=content").await;
    assert_eq!((names(&first).len(), &first["listing"]["pages"]), (48, &json!(2)));
    assert_eq!(first["listing"]["total"], 51);
    let last = listing(&app, &admin, "category=content&page=99").await;
    assert_eq!((names(&last).len(), &last["listing"]["page"]), (3, &json!(2)));
    assert_eq!(names(&last).last().map(String::as_str), Some("logo.png"));
    let found = listing(&app, &admin, "category=content&q=LOGO").await;
    assert_eq!(names(&found), ["logo.png"]);
}

/// No request of the screen reaches a file outside the folder it names.
#[laravel::test(app = support::create)]
async fn no_request_leaves_the_media_tree(app: Application) {
    let (admin, disk) = manager().await;
    disk.put("file/secret.pdf", b"%PDF-1.7".to_vec()).await.unwrap();
    disk.put("content/a.png", png()).await.unwrap();
    for folder in [
        "..",
        "../file",
        "a/../../file",
        "%2e%2e",
        "..\\file",
        "/file",
        "thumbs",
        ".",
    ] {
        let query = support::media::escaped(folder);
        app.get(format!("{UPLOADS}/list?category=content&folder={query}"))
            .acting_as(&admin)
            .header("accept", "application/json")
            .await
            .assert_not_found();
        for action in ["file/delete", "folder", "folder/delete"] {
            change(
                &app,
                &admin,
                action,
                json!({ "category": "content", "folder": folder, "name": "secret.pdf" }),
            )
            .await
            .assert_not_found();
        }
    }
    for name in ["../file/secret.pdf", "..\\file\\secret.pdf", "/etc/passwd", ".."] {
        let fields = json!({ "category": "content", "name": name, "new_name": "mine" });
        change(&app, &admin, "file/delete", fields.clone())
            .await
            .assert_invalid(&["name"]);
        change(&app, &admin, "file/rename", fields)
            .await
            .assert_invalid(&["new_name"]);
    }
    disk.assert_exists("file/secret.pdf").await;
    disk.assert_exists("content/a.png").await;
}

/// A folder that is not there is not found; a category without files yet is empty.
#[laravel::test(app = support::create)]
async fn a_missing_folder_is_not_found_and_an_unused_category_is_empty(app: Application) {
    let (admin, _disk) = manager().await;
    let empty = listing(&app, &admin, "category=avatar").await;
    assert_eq!(empty["listing"]["total"], 0);
    app.get(format!("{UPLOADS}/list?category=avatar&folder=gone"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .await
        .assert_not_found();
    support::media::upload(
        &app,
        &admin,
        &[("category", "avatar"), ("folder", "gone")],
        "a.png",
        png(),
    )
    .await
    .assert_not_found();
}
