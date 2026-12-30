//! Feature-Test: the operation log is read by whoever is allowed on its screen, shows what was submitted to
//! administrators only, is deleted by administrators only, and is cleaned of old rows once a day.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-livewire-operation-log
// @aidlc-adr ADR-admin-shell-operation-log-middleware

mod support;

use gp247_core::admin_shell::infrastructure::log_retention::remove_old_rows;
use gp247_core::testing::assert_crate_page;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::operations::{LOG, administrator, old_row, rows};

/// Paths of the listed rows, in order, for the query string `query`.
async fn listed(app: &Application, admin: &gp247_core::admin_shell::AdminUser, query: &str) -> Vec<String> {
    let page = app
        .get(format!("{LOG}?{query}"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.prop("rows.data")
        .and_then(Value::as_array)
        .expect("rows")
        .iter()
        .map(|row| row["path"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Test application of a site that keeps rows for fewer days than allowed.
fn keeping_five_days() -> Application {
    support::configure().with_env("GP247_ADMIN_LOG_KEEP_DAYS", "5").create()
}

/// Newest first; searched by name, path and address; sorted and paged by the server.
#[laravel::test(app = support::create)]
async fn rows_are_searched_sorted_and_paged(app: Application) {
    let admin = administrator("owner").await;
    support::staff("clerk").await;
    old_row("AU-owner", "/a/first", 3).await;
    old_row("AU-clerk", "/a/second", 2).await;
    old_row("AU-gone", "/a/third", 1).await;
    assert_eq!(listed(&app, &admin, "").await, ["/a/third", "/a/second", "/a/first"]);
    assert_eq!(listed(&app, &admin, "q=clerk").await, ["/a/second"]);
    assert_eq!(listed(&app, &admin, "q=third").await, ["/a/third"]);
    assert_eq!(listed(&app, &admin, "q=10.0.0").await.len(), 3);
    assert_eq!(listed(&app, &admin, "q=100%25").await.len(), 0);
    assert_eq!(
        listed(&app, &admin, "sort=path&dir=asc").await,
        ["/a/first", "/a/second", "/a/third"]
    );
    assert_eq!(listed(&app, &admin, "per_page=2&page=2").await, ["/a/first"]);
    assert_eq!(
        listed(&app, &admin, "sort=input&dir=asc").await.len(),
        3,
        "an unknown order is ignored"
    );
}

/// An administrator sees the fields that were submitted; somebody only allowed to read sees who, when and how it ended.
#[laravel::test(app = support::create)]
async fn the_submitted_fields_are_shown_to_administrators_only(app: Application) {
    let admin = administrator("owner").await;
    let auditor = support::staff("auditor").await;
    support::grant_role(&auditor, "view.all").await;
    old_row("AU-owner", "/a/first", 1).await;

    let page = app.get(LOG).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::security/OperationLog", env!("CARGO_MANIFEST_DIR"));
    page.equals("administrator", true)
        .equals("rows.data.0.data.title", "Lamp")
        .equals("rows.data.0.result", "done")
        .equals("rows.data.0.username", "owner");
    let page = app.get(LOG).acting_as(&auditor).await.assert_ok().assert_inertia();
    page.equals("administrator", false)
        .equals("rows.data.0.data", Value::Null)
        .equals("rows.data.0.result", "done");
}

/// Without a permission for it the screen stays closed.
#[laravel::test(app = support::create)]
async fn the_screen_is_closed_without_its_permission(app: Application) {
    administrator("owner").await;
    let clerk = support::staff("clerk").await;
    app.get(LOG).acting_as(&clerk).await.assert_forbidden();
}

/// An administrator deletes chosen rows, and that leaves a row of its own naming them.
#[laravel::test(app = support::create)]
async fn deleting_rows_leaves_a_row_telling_who_deleted_which(app: Application) {
    let admin = administrator("owner").await;
    let gone = old_row("AU-owner", "/a/first", 2).await;
    let kept = old_row("AU-owner", "/a/second", 1).await;
    app.post(format!("{LOG}/delete"))
        .acting_as(&admin)
        .from(LOG)
        .json(json!({ "ids": [gone] }))
        .await
        .assert_redirect_to(LOG);
    let left = rows().await;
    assert_eq!(left.len(), 2);
    assert_eq!(left[0].id, kept);
    assert_eq!(left[1].path, format!("{LOG}/delete"));
    assert_eq!(
        left[1].content(),
        json!({ "result": "done", "data": { "ids": [gone] } })
    );
}

/// Neither a reader nor somebody given the whole screen deletes a row.
#[laravel::test(app = support::create)]
async fn nobody_but_an_administrator_deletes_rows(app: Application) {
    administrator("owner").await;
    let id = old_row("AU-owner", "/a/first", 1).await;
    let auditor = support::staff("auditor").await;
    support::grant_role(&auditor, "view.all").await;
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "log.full", "ANY::gp247_admin/log/*").await;
    for user in [&auditor, &clerk] {
        app.post(format!("{LOG}/delete"))
            .acting_as(user)
            .json(json!({ "ids": [id] }))
            .await
            .assert_forbidden();
    }
    let rows = rows().await;
    assert_eq!(rows[0].id, id);
    assert_eq!([rows[1].result(), rows[2].result()], ["denied", "denied"]);
}

/// The daily cleaning removes the rows past their year and no other.
#[laravel::test(app = support::create)]
async fn only_rows_past_their_time_are_cleaned(_app: Application) {
    administrator("owner").await;
    old_row("AU-owner", "/a/old", 366).await;
    let kept = old_row("AU-owner", "/a/kept", 364).await;
    remove_old_rows().await;
    let ids: Vec<i64> = rows().await.iter().map(|row| row.id).collect();
    assert_eq!(ids, [kept]);
}

/// However few days the site asks for, ninety are kept.
#[laravel::test(app = keeping_five_days)]
async fn ninety_days_are_always_kept(_app: Application) {
    administrator("owner").await;
    old_row("AU-owner", "/a/old", 91).await;
    let kept = old_row("AU-owner", "/a/kept", 89).await;
    remove_old_rows().await;
    let ids: Vec<i64> = rows().await.iter().map(|row| row.id).collect();
    assert_eq!(ids, [kept]);
}
