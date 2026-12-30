//! Feature-Test: files reach the media library only by what they really contain, under names that cannot harm or replace
//! anything.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-media-manager

mod support;

use image::ImageFormat;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::media::{UPLOADS, docx, file_of, manager, names, on_disk, picture, png, png_header, upload, uploaded};

/// An uploaded picture lands in its category and is listed with the address records store.
#[laravel::test(app = support::create)]
async fn an_uploaded_picture_is_stored_in_its_category_and_listed(app: Application) {
    let (admin, disk) = manager().await;
    let file = uploaded(&app, &admin, &[("category", "content")], "Áo thun Đỏ (2026).PNG").await;
    let url = file["url"].as_str().expect("address").to_owned();
    assert!(url.starts_with("/data/content/ao-thun-do-2026-"), "{url}");
    assert!(url.ends_with(".png"), "{url}");
    disk.assert_exists(&on_disk(&file["url"])).await;

    let shown = support::media::listing(&app, &admin, "category=content").await;
    assert_eq!(names(&shown), [file["name"].as_str().unwrap()]);
    assert_eq!(shown["listing"]["files"][0]["url"], url.as_str());
    assert_eq!(shown["listing"]["files"][0]["image"], true);
}

/// Every accepted picture type is stored with the extension of its contents, whatever its name says.
#[laravel::test(app = support::create)]
async fn a_picture_gets_the_extension_of_its_contents(app: Application) {
    let (admin, _disk) = manager().await;
    for (format, extension) in [
        (ImageFormat::Jpeg, ".jpg"),
        (ImageFormat::Gif, ".gif"),
        (ImageFormat::WebP, ".webp"),
    ] {
        let response = upload(
            &app,
            &admin,
            &[("category", "content")],
            "photo.png",
            picture(30, 30, format),
        )
        .await;
        response.assert_created();
        let name = file_of(&response)["name"].as_str().unwrap().to_owned();
        assert!(name.ends_with(extension), "{name}");
    }
}

/// A page, a drawing with scripts or a program dressed up as a picture is refused and nothing is stored.
#[laravel::test(app = support::create)]
async fn a_disguised_file_is_refused(app: Application) {
    let (admin, _disk) = manager().await;
    for contents in [
        b"<!doctype html><script>alert(1)</script>".to_vec(),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"/>".to_vec(),
        b"<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(),
        b"<?php echo 1;".to_vec(),
        b"MZ\x90\x00\x03\x00\x00\x00".to_vec(),
        b"plain text".to_vec(),
    ] {
        upload(&app, &admin, &[("category", "file")], "photo.png", contents)
            .await
            .assert_invalid(&["file"]);
    }
    // The signature of a PNG alone is no picture.
    upload(
        &app,
        &admin,
        &[("category", "content")],
        "photo.png",
        png()[..20].to_vec(),
    )
    .await
    .assert_invalid(&["file"]);
    let shown = support::media::listing(&app, &admin, "category=file").await;
    assert_eq!(shown["listing"]["total"], 0);
}

/// Documents go to the file category only.
#[laravel::test(app = support::create)]
async fn documents_are_only_taken_by_the_file_category(app: Application) {
    let (admin, _disk) = manager().await;
    let pdf = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\n".to_vec();
    for (name, contents, extension) in [("Catalogue.pdf", pdf, ".pdf"), ("Terms.docx", docx(), ".docx")] {
        upload(&app, &admin, &[("category", "content")], name, contents.clone())
            .await
            .assert_invalid(&["file"]);
        let response = upload(&app, &admin, &[("category", "file")], name, contents).await;
        response.assert_created();
        let file = file_of(&response);
        assert!(file["name"].as_str().unwrap().ends_with(extension), "{file}");
        assert_eq!(file["image"], false);
    }
}

/// Two files of the same name both stay.
#[laravel::test(app = support::create)]
async fn a_file_never_replaces_another_one(app: Application) {
    let (admin, disk) = manager().await;
    let first = uploaded(&app, &admin, &[("category", "content")], "hero.png").await;
    let second = uploaded(&app, &admin, &[("category", "content")], "hero.png").await;
    assert_ne!(first["url"], second["url"]);
    disk.assert_exists(&on_disk(&first["url"])).await;
    disk.assert_exists(&on_disk(&second["url"])).await;
}

/// The name a browser sends decides neither the folder nor a dangerous extension.
#[laravel::test(app = support::create)]
async fn the_name_sent_by_the_browser_cannot_choose_a_place(app: Application) {
    let (admin, _disk) = manager().await;
    for name in [
        "../../../etc/cron.d/x.png",
        "..\\..\\x.png",
        "shell.php",
        "a/b/c.png",
        ".htaccess",
    ] {
        let file = uploaded(&app, &admin, &[("category", "content")], name).await;
        let path = on_disk(&file["url"]);
        assert_eq!(path.matches('/').count(), 1, "{name} → {path}");
        assert!(
            path.starts_with("content/") && path.ends_with(".png"),
            "{name} → {path}"
        );
    }
}

/// A picture that would unpack into gigabytes is refused from its header; a file over the limit is refused as well.
#[laravel::test(app = support::create)]
async fn oversized_files_and_pictures_are_refused(app: Application) {
    let (admin, _disk) = manager().await;
    for (width, height) in [(50_000, 50_000), (12_001, 10), (9_000, 9_000)] {
        upload(
            &app,
            &admin,
            &[("category", "content")],
            "bomb.png",
            png_header(width, height),
        )
        .await
        .assert_invalid(&["file"]);
    }
    let mut heavy = png();
    heavy.resize(25 * 1024 * 1024 + 1024, 0);
    upload(&app, &admin, &[("category", "content")], "heavy.png", heavy)
        .await
        .assert_invalid(&["file"]);
}

/// A category that does not exist takes nothing.
#[laravel::test(app = support::create)]
async fn an_unknown_category_is_not_found(app: Application) {
    let (admin, _disk) = manager().await;
    for category in ["nope", "../content", "Content"] {
        upload(&app, &admin, &[("category", category)], "a.png", png())
            .await
            .assert_not_found();
    }
}

/// Every address of the media tree answers with a policy under which nothing runs, however the address is written.
#[laravel::test(app = support::create)]
async fn addresses_of_the_media_tree_answer_without_any_right_to_run(app: Application) {
    gp247_core::testing::assert_test_database().await;
    let policy = |response: &laravel::testing::TestResponse| {
        response
            .headers()
            .get("content-security-policy")
            .map(|value| value.to_str().unwrap().to_owned())
    };
    for address in ["/data/content/any.png", "/%64ata/content/any.png"] {
        let served = app.get(address).await;
        assert!(
            policy(&served).is_some_and(|p| p.starts_with("sandbox")),
            "{address}: {:?}",
            policy(&served)
        );
    }
    let page = app.get("/gp247_admin/auth/login").await;
    assert!(!policy(&page).is_some_and(|p| p.starts_with("sandbox")));
}

/// The screen offers the categories of the site with the types each takes.
#[laravel::test(app = support::create)]
async fn the_screen_lists_the_categories_of_the_site(app: Application) {
    let (admin, _disk) = manager().await;
    let page = app.get(UPLOADS).acting_as(&admin).await.assert_ok().assert_inertia();
    gp247_core::testing::assert_crate_page(&page, "core::media/Index", env!("CARGO_MANIFEST_DIR"));
    let categories = page.prop("categories").and_then(Value::as_array).cloned().unwrap();
    let keys: Vec<_> = categories.iter().map(|c| c["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["content", "logo", "avatar", "language", "file", "other"]);
    assert!(!categories[0]["accept"].as_str().unwrap().contains("svg"));
}

/// The picture the shop publishes does not say where it was taken.
#[laravel::test(app = support::create)]
async fn a_photo_is_published_without_the_notes_of_its_camera(app: Application) {
    let (admin, disk) = manager().await;
    let mut photo = png();
    let note = [&b"tEXt"[..], b"Location\0HANOI 21.0"].concat();
    let mut crc = flate2::Crc::new();
    crc.update(&note);
    let length = u32::try_from(note.len() - 4).unwrap().to_be_bytes();
    photo.splice(33..33, [&length[..], &note, &crc.sum().to_be_bytes()].concat());
    let answer = upload(&app, &admin, &[("category", "content")], "home.png", photo).await;
    answer.assert_created();
    let kept = disk
        .get(&on_disk(&file_of(&answer)["url"]))
        .await
        .expect("the stored picture");
    assert_eq!(kept.as_ref(), png().as_slice(), "the picture itself is unchanged");
}
