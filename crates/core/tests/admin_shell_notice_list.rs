//! Feature-Test: administrators read, search, mark and delete their own notices and never those of somebody else; a
//! notice leads to its record, and old ones are removed.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::admin_shell::infrastructure::notice_retention::remove_old_notices;
use gp247_core::testing::assert_crate_page;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::operations::administrator;

const NOTICES: &str = "/gp247_admin/notice";

/// Inserts a notice of `kind` about `record` for `admin`, last changed `days` days ago; its id.
async fn insert(admin: &str, kind: &str, record: &str, content: &str, read: bool, days: i32) -> i64 {
    let status = i32::from(read);
    db::query!(
        "INSERT INTO gp247_admin_notice (type, type_id, status, admin_id, admin_created, content, created_at, updated_at)
         VALUES ({kind}, {record}, {status}, {admin}, '0', {content},
                 (now() AT TIME ZONE 'UTC') - make_interval(days => {days}),
                 (now() AT TIME ZONE 'UTC') - make_interval(days => {days})) RETURNING id"
    )
    .scalar::<i64>()
    .await
    .expect("insert a notice")
    .expect("id")
}

/// Ids and states of all notices.
async fn stored() -> Vec<(i64, i32)> {
    db::query!("SELECT id, status FROM gp247_admin_notice ORDER BY id")
        .select_as::<(i64, i32)>()
        .await
        .expect("read the notices")
}

/// Texts of the notices listed for the query string `query`.
async fn listed(app: &Application, admin: &AdminUser, query: &str) -> Vec<String> {
    let page = app
        .get(format!("{NOTICES}?{query}"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.prop("rows.data")
        .and_then(Value::as_array)
        .expect("rows")
        .iter()
        .map(|row| row["text"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Everybody reads their own notices in the bell and on the screen, translated; what they were told about a screen that
/// was closed to them since is no longer shown.
#[laravel::test(app = support::create)]
async fn everybody_reads_their_own_notices(app: Application) {
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "user.view", "GET::gp247_admin/user").await;
    insert("AU-clerk", "Alert", "app_key", "admin.alerts.closed", false, 1).await;
    insert(
        "AU-clerk",
        "Admin",
        "AU-1",
        "admin.notice.gp247_new_admin_add::name__<b>Ana",
        true,
        2,
    )
    .await;
    insert("AU-clerk", "Gone", "1", "a text of another program", false, 1).await;
    insert(
        "AU-owner",
        "Admin",
        "AU-1",
        "admin.notice.gp247_new_admin_add::name__Secret",
        false,
        1,
    )
    .await;

    let page = app.get(NOTICES).acting_as(&clerk).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::notice/Index", env!("CARGO_MANIFEST_DIR"));
    page.equals("unread", 1)
        .equals("rows.total", 2)
        .equals("rows.data.0.kind", "Gone")
        .equals("rows.data.1.text", "New admin account <b>Ana has been added")
        .equals("kinds", json!([{ "key": "Admin", "label": "Users" }]))
        .equals("keepDays", json!({ "read": 90, "all": 365 }));
    let bell: Value = app
        .get(format!("{NOTICES}/latest"))
        .acting_as(&clerk)
        .await
        .assert_ok()
        .assert_header("cache-control", "no-store, private")
        .json();
    assert_eq!(bell["restAfter"], json!(3600), "half the time an idle session lasts");
    assert_eq!(bell["unread"], json!(1));
    assert_eq!(bell["items"].as_array().map(Vec::len), Some(2));
    assert!(!bell.to_string().contains("Secret"));
    support::revoke_permissions(&clerk).await;
    let page = app.get(NOTICES).acting_as(&clerk).await.assert_ok().assert_inertia();
    page.equals("rows.total", 1).equals("rows.data.0.kind", "Gone");
}

/// The bell shows the ten newest; the screen shows twenty a page.
#[laravel::test(app = support::create)]
async fn the_newest_come_first_and_the_rest_by_page(app: Application) {
    let owner = administrator("owner").await;
    for number in 1..=23 {
        insert("AU-owner", "Admin", "", &format!("notice {number}"), false, 1).await;
    }
    let bell: Value = app.get(format!("{NOTICES}/latest")).acting_as(&owner).await.json();
    assert_eq!(bell["unread"], json!(23));
    assert_eq!(bell["items"].as_array().map(Vec::len), Some(10));
    assert_eq!(bell["items"][0]["text"], json!("notice 23"));
    assert_eq!(listed(&app, &owner, "").await.len(), 20);
    assert_eq!(
        listed(&app, &owner, "page=2").await,
        ["notice 3", "notice 2", "notice 1"]
    );
}

/// The keyword is searched in the text as the administrator reads it, its values, the kind and the record's id.
#[laravel::test(app = support::create)]
async fn notices_are_searched_and_filtered(app: Application) {
    let owner = administrator("owner").await;
    insert(
        "AU-owner",
        "Admin",
        "AU-77",
        "admin.notice.gp247_new_admin_add::name__Ana",
        false,
        3,
    )
    .await;
    insert(
        "AU-owner",
        "Plugins",
        "Banner",
        "admin.notice.gp247_plugins_install::name__Banner",
        true,
        2,
    )
    .await;
    let (ana, banner) = (
        "New admin account Ana has been added",
        "Plugin Banner has just installed",
    );
    assert_eq!(listed(&app, &owner, "q=ACCOUNT").await, [ana]);
    assert_eq!(listed(&app, &owner, "q=ana").await, [ana]);
    assert_eq!(listed(&app, &owner, "q=au-77").await, [ana]);
    assert_eq!(listed(&app, &owner, "q=plugins").await, [banner], "the kind");
    assert_eq!(
        listed(&app, &owner, "q=account%20Ana%20added").await,
        [ana],
        "as it reads"
    );
    assert!(listed(&app, &owner, "q=ana%20installed").await.is_empty(), "every word");
    assert!(listed(&app, &owner, "q=gp247_new").await.is_empty(), "not the key");
    assert!(listed(&app, &owner, "q=name").await.is_empty(), "not a placeholder");
    assert!(listed(&app, &owner, "q=100%25").await.is_empty());
    assert_eq!(listed(&app, &owner, "state=unread").await, [ana]);
    assert_eq!(listed(&app, &owner, "state=read").await, [banner]);
    assert_eq!(listed(&app, &owner, "kind=Admin").await, [ana]);
    assert_eq!(
        listed(&app, &owner, "kind=nothing&state=x").await.len(),
        2,
        "unknown filters"
    );
}

/// Marking and deleting touch one's own notices only, whatever ids are sent.
#[laravel::test(app = support::create)]
async fn nobody_touches_the_notices_of_somebody_else(app: Application) {
    let clerk = support::staff("clerk").await;
    let own = insert("AU-clerk", "Admin", "", "own", false, 1).await;
    let kept = insert("AU-clerk", "Admin", "", "kept", false, 1).await;
    let foreign = insert("AU-owner", "Admin", "", "foreign", false, 1).await;
    let post = async |action: &str, form: Value| {
        app.post(format!("{NOTICES}/{action}"))
            .acting_as(&clerk)
            .from(NOTICES)
            .header("x-inertia", "true")
            .json(form)
            .await
            .assert_redirect_to(NOTICES);
    };
    post("read", json!({ "ids": [own, foreign] })).await;
    assert_eq!(stored().await, [(own, 1), (kept, 0), (foreign, 0)]);
    post("read", json!({ "all": true })).await;
    assert_eq!(stored().await, [(own, 1), (kept, 1), (foreign, 0)]);
    post("delete", json!({ "ids": [own, foreign] })).await;
    assert_eq!(stored().await, [(kept, 1), (foreign, 0)]);
    app.post(format!("{NOTICES}/{foreign}/open"))
        .acting_as(&clerk)
        .await
        .assert_not_found();
    app.post(format!("{NOTICES}/delete"))
        .acting_as(&clerk)
        .json(json!({ "ids": [] }))
        .await
        .assert_invalid(&["ids"]);
}

/// The bell marks everything as read without getting a page back; reading with a link is not possible.
#[laravel::test(app = support::create)]
async fn the_bell_marks_without_a_page(app: Application) {
    let clerk = support::staff("clerk").await;
    let id = insert("AU-clerk", "Admin", "", "own", false, 1).await;
    app.get(format!("{NOTICES}/read"))
        .acting_as(&clerk)
        .await
        .assert_status(405);
    app.post(format!("{NOTICES}/read"))
        .acting_as(&clerk)
        .json(json!({ "all": true }))
        .await
        .assert_status(204);
    assert_eq!(stored().await, [(id, 1)]);
}

/// A notice leads to its record and marks everything said about that record; without the permission, or with a kind no
/// crate knows any more, it leads to the list.
#[laravel::test(app = support::create)]
async fn a_notice_leads_to_its_record(app: Application) {
    let owner = administrator("owner").await;
    let clerk = support::staff("clerk").await;
    let open = async |admin: &AdminUser, id: i64| app.post(format!("{NOTICES}/{id}/open")).acting_as(admin).await;
    let earlier = insert("AU-owner", "Plugins", "Banner", "a", false, 2).await;
    let other = insert("AU-owner", "Plugins", "Clock", "b", false, 1).await;
    let latest = insert("AU-owner", "Plugins", "Banner", "c", false, 1).await;
    open(&owner, latest).await.assert_redirect_to("/gp247_admin/extension");
    assert_eq!(stored().await, [(earlier, 1), (other, 0), (latest, 1)]);

    let closed = insert("AU-clerk", "Plugins", "Banner", "d", false, 1).await;
    open(&clerk, closed).await.assert_redirect_to(NOTICES);
    let unknown = insert("AU-owner", "Gone", "1", "e", false, 1).await;
    open(&owner, unknown).await.assert_redirect_to(NOTICES);
}

/// Read notices leave after 90 days, unread ones after a year; what was read lately stays, however old it is.
#[laravel::test(app = support::create)]
async fn old_notices_are_removed(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert("AU-1", "Admin", "", "read long ago", true, 91).await;
    let read = insert("AU-1", "Admin", "", "read", true, 89).await;
    let unread = insert("AU-1", "Admin", "", "unread", false, 364).await;
    insert("AU-1", "Admin", "", "unread for a year", false, 366).await;
    let lately = insert("AU-1", "Admin", "", "read lately", true, 300).await;
    db::query!("UPDATE gp247_admin_notice SET updated_at = now() AT TIME ZONE 'UTC' WHERE id = {lately}")
        .update()
        .await
        .expect("read it now");
    remove_old_notices().await;
    assert_eq!(stored().await, [(read, 1), (unread, 0), (lately, 1)]);
}

/// Test application of a site that asks for less time than allowed.
fn keeping_one_day() -> Application {
    support::configure()
        .with_env("GP247_NOTICE_READ_KEEP_DAYS", "1")
        .with_env("GP247_NOTICE_KEEP_DAYS", "many")
        .create()
}

/// A notice is kept for a week at the least, and a time that cannot be read counts as the default.
#[laravel::test(app = keeping_one_day)]
async fn notices_are_kept_for_a_week_at_the_least(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let read = insert("AU-1", "Admin", "", "read", true, 6).await;
    insert("AU-1", "Admin", "", "read", true, 8).await;
    let unread = insert("AU-1", "Admin", "", "unread", false, 300).await;
    remove_old_notices().await;
    assert_eq!(stored().await, [(read, 1), (unread, 0)]);
}
