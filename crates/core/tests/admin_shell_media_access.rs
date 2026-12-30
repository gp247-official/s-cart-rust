//! Feature-Test: who may look at and who may change the media library.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-story US-admin-lfm-write-forgery-guard
// @aidlc-story US-rbac-handler-authorization
// @aidlc-adr ADR-admin-shell-media-manager

mod support;

use laravel::testing::prelude::*;
use serde_json::json;
use support::media::{UPLOADS, change, listing, manager, names, png, upload};

/// The writes of the screen.
const WRITES: [&str; 5] = ["file", "file/rename", "file/delete", "folder", "folder/delete"];

/// Without a permission for the media library nothing opens, and nothing is stored.
#[laravel::test(app = support::create)]
async fn an_administrator_without_the_permission_is_refused(app: Application) {
    let (_manager, _disk) = manager().await;
    let other = support::staff("clerk").await;
    app.get(UPLOADS).acting_as(&other).await.assert_forbidden();
    app.get(format!("{UPLOADS}/list?category=content"))
        .acting_as(&other)
        .header("accept", "application/json")
        .await
        .assert_forbidden();
    for action in WRITES {
        change(&app, &other, action, json!({ "category": "content", "name": "a" }))
            .await
            .assert_forbidden();
    }
    app.get(UPLOADS).await.assert_redirect();
}

/// Someone who may only look sees the files and can change none.
#[laravel::test(app = support::create)]
async fn an_administrator_who_may_only_view_changes_nothing(app: Application) {
    let (_manager, disk) = manager().await;
    disk.put("content/a.png", png()).await.unwrap();
    let viewer = support::staff("viewer").await;
    support::grant_role(&viewer, "view.all").await;
    assert_eq!(names(&listing(&app, &viewer, "category=content").await), ["a.png"]);
    upload(&app, &viewer, &[("category", "content")], "b.png", png())
        .await
        .assert_forbidden();
    for action in WRITES {
        change(
            &app,
            &viewer,
            action,
            json!({ "category": "content", "name": "a.png", "new_name": "b" }),
        )
        .await
        .assert_forbidden();
    }
    disk.assert_exists("content/a.png").await;
}

/// A request another site makes the browser send changes nothing.
#[laravel::test(app = support::create)]
async fn a_request_forged_by_another_site_is_refused(app: Application) {
    let (admin, disk) = manager().await;
    disk.put("content/a.png", png()).await.unwrap();
    for action in WRITES {
        let response = app
            .post(format!("{UPLOADS}/{action}"))
            .acting_as(&admin)
            .header("sec-fetch-site", "cross-site")
            .header("accept", "application/json")
            .json(json!({ "category": "content", "name": "a.png" }))
            .await;
        assert!(response.status().is_client_error(), "{action}: {}", response.status());
        assert_ne!(response.status().as_u16(), 422, "{action} reached the handler");
    }
    disk.assert_exists("content/a.png").await;
}

/// Opening an address never changes a file: the writes answer to `POST` only.
#[laravel::test(app = support::create)]
async fn no_write_answers_to_a_plain_link(app: Application) {
    let (admin, disk) = manager().await;
    disk.put("content/a.png", png()).await.unwrap();
    for action in WRITES {
        let response = app
            .get(format!("{UPLOADS}/{action}?category=content&name=a.png&new_name=b"))
            .acting_as(&admin)
            .await;
        assert!(response.status().is_client_error(), "{action}: {}", response.status());
    }
    disk.assert_exists("content/a.png").await;
}
