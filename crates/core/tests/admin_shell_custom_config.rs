//! Feature-Test: the site owner keeps free settings on the Custom config screen: the list searches, sorts and
//! pages from the address bar, the edit panel opens beside it, and saving or deleting never loses the list's
//! place or touches another store's rows.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-001
// @aidlc-story US-UI-002
// @aidlc-story US-UI-003
// @aidlc-story US-UI-005
// @aidlc-story US-UI-006
// @aidlc-story US-LW-002
// @aidlc-story US-LW-003
// @aidlc-story US-LW-007
// @aidlc-story US-AUI-004
// @aidlc-story US-AUI-two-panel-state-preservation
// @aidlc-story US-admin-shell-list-search-trim
// @aidlc-story US-admin-shell-list-search-scope-hint
// @aidlc-story US-admin-shell-store-scoped-resource
// @aidlc-adr ADR-admin-shell-list-form-protocol

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

const LIST: &str = "/gp247_admin/config/custom";
const OTHER_STORE: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

/// Creates an administrator (rolled back with the test), with the default translations in place.
async fn administrator() -> AdminUser {
    support::seed_translations().await;
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    support::grant_role(&admin, "administrator").await;
    admin
}

/// Inserts a custom config row of `store` and returns its id.
async fn row(store: &str, key: &str, value: &str, detail: &str) -> i32 {
    db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, detail, store_id, sort)
           VALUES ('', 'admin_custom_config', {key}, {value}, {detail}, {store}, 0) RETURNING id"#
    )
    .scalar::<i32>()
    .await
    .expect("insert row")
    .expect("row id")
}

/// The value column of a row.
#[derive(Debug, db::FromRow)]
struct ValueRow {
    value: Option<String>,
}

/// Stored value of row `key` in the root store.
async fn value_of(key: &str) -> Option<Option<String>> {
    db::query!("SELECT value FROM gp247_admin_config WHERE key = {key} AND store_id = '1'")
        .select_one_as::<ValueRow>()
        .await
        .expect("select row")
        .map(|row| row.value)
}

/// A new key is added to the root store with its value as typed (markup kept, outer spaces dropped) and opens
/// in the edit panel next to the list.
#[laravel::test(app = support::create)]
async fn a_new_setting_is_added_and_opens_in_the_edit_panel(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let page = app.get(LIST).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::config/CustomConfig", env!("CARGO_MANIFEST_DIR"));
    page.equals("active", "custom")
        .equals("rows.total", 0)
        .equals("noResult", "No records found.")
        .equals("columns.0.key", "key")
        .equals("searchHint", "Searching in: Key config, Value, Config detail");

    let response = app
        .post(LIST)
        .from(LIST)
        .acting_as(&admin)
        .form([
            ("key", " hotline "),
            ("value", "  <b>1900 1234</b> "),
            ("detail", "Phone shown in the header"),
        ])
        .await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect").to_string();
    assert!(location.contains("edit=") && location.contains("page=1"), "{location}");
    assert_eq!(value_of("hotline").await, Some(Some("<b>1900 1234</b>".into())));

    app.get(location.as_str())
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("rows.data.0.key", "hotline")
        .equals("editing.key", "hotline")
        .equals("editMissing", false);
}

/// An empty key, a malformed key, a key the store already uses (under any code) or a key of a field on a
/// configuration form is refused.
#[laravel::test(app = support::create)]
async fn empty_malformed_or_taken_keys_are_refused(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    row("1", "hotline", "1", "").await;
    db::query!("INSERT INTO gp247_admin_config (\"group\", code, key, value, store_id) VALUES ('', 'admin_config', 'ADMIN_NAME', 'x', '1')")
        .insert()
        .await
        .expect("insert setting");

    for key in [" \u{3000}", "has space", "hotline", "ADMIN_NAME", "smtp_password"] {
        app.post(LIST)
            .from(LIST)
            .acting_as(&admin)
            .form([("key", key), ("value", "v")])
            .await
            .assert_redirect_back_with_errors(&["key"]);
    }
}

/// The keyword is searched without its outer spaces, in key, value and description, ignoring case; a search
/// that finds nothing says what was searched where.
#[laravel::test(app = support::create)]
async fn the_search_trims_the_keyword_and_says_where_it_searched(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    row("1", "hotline", "1900", "Phone").await;
    row("1", "facebook_url", "https://facebook.example", "Fan page").await;

    let found = app
        .get(format!("{LIST}?q=%E3%80%80%20FAN%20PAGE%20"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    found
        .equals("rows.total", 1)
        .equals("rows.data.0.key", "facebook_url")
        .equals("list.q", "FAN PAGE");

    app.get(format!("{LIST}?q=zalo"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("rows.total", 0)
        .equals(
            "noResult",
            "No results for \"zalo\" in Key config, Value, Config detail.",
        );
}

/// Only columns the screen allows are sorted on; a bookmark with a bad column or page size falls back to the
/// default order and size instead of failing.
#[laravel::test(app = support::create)]
async fn only_allowed_columns_sort_and_bad_bookmarks_fall_back(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    row("1", "a_key", "zeta", "").await;
    row("1", "b_key", "alpha", "").await;

    app.get(format!("{LIST}?sort=value&dir=asc"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("rows.data.0.key", "b_key")
        .equals("list.sort", "value");
    app.get(format!("{LIST}?sort=id;DROP&dir=sideways&per_page=5000&page=0"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("rows.data.0.key", "a_key")
        .equals("list.sort", "key")
        .equals("list.perPage", 20)
        .equals("list.page", 1);
}

/// Saving a row on the second page keeps the keyword, the order and the page, with the row still open.
#[laravel::test(app = support::create)]
async fn saving_a_row_keeps_the_list_where_it_was(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let mut last = 0;
    for n in 0..25 {
        last = row("1", &format!("key_{n:02}"), "v", "").await;
    }

    let response = app
        .post(format!("{LIST}/{last}"))
        .from(format!("{LIST}?page=2&edit={last}").as_str())
        .acting_as(&admin)
        .form([
            ("value", "changed"),
            ("detail", "note"),
            ("list[q]", "key_"),
            ("list[sort]", "key"),
            ("list[dir]", "asc"),
            ("list[per_page]", "20"),
        ])
        .await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect").to_string();
    for part in [
        "q=key_",
        "sort=key",
        "dir=asc",
        "page=2",
        "per_page=20",
        &format!("edit={last}"),
    ] {
        assert!(location.contains(part), "{part} missing in {location}");
    }
    assert_eq!(value_of("key_24").await, Some(Some("changed".into())));
}

/// A row of another store cannot be opened, saved or deleted from this store, whatever id is sent.
#[laravel::test(app = support::create)]
async fn rows_of_another_store_are_out_of_reach(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    support::insert_store(OTHER_STORE, "vendor", "vendor.example.com").await;
    let foreign = row(OTHER_STORE, "hotline", "other store", "").await;

    app.get(format!("{LIST}?edit={foreign}"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("rows.total", 0)
        .equals("editing", serde_json::Value::Null)
        .equals("editMissing", true);
    app.post(format!("{LIST}/{foreign}"))
        .acting_as(&admin)
        .form([("value", "hijacked")])
        .await
        .assert_not_found();
    app.post(format!("{LIST}/delete"))
        .from(LIST)
        .acting_as(&admin)
        .form([("ids[]", foreign.to_string().as_str())])
        .await
        .assert_redirect();
    let value = db::query!("SELECT value FROM gp247_admin_config WHERE id = {foreign}")
        .scalar::<String>()
        .await
        .expect("select foreign row");
    assert_eq!(value.as_deref(), Some("other store"));
}

/// Selected rows are deleted together and the list says so.
#[laravel::test(app = support::create)]
async fn selected_rows_are_deleted_together(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let first = row("1", "one", "1", "").await;
    let second = row("1", "two", "2", "").await;
    row("1", "three", "3", "").await;

    app.post(format!("{LIST}/delete"))
        .from(LIST)
        .acting_as(&admin)
        .form([
            ("ids[]", first.to_string().as_str()),
            ("ids[]", second.to_string().as_str()),
        ])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .flash("status", "Deleted 2 rows.")
        .equals("rows.total", 1)
        .equals("rows.data.0.key", "three");
}

/// Deleting rows keeps the list's page and the open edit panel while they still exist; a page left empty gives
/// way to the last page, and a deleted row closes its panel.
#[laravel::test(app = support::create)]
async fn deleting_rows_keeps_the_page_and_the_open_panel(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let mut ids = Vec::new();
    for n in 0..25 {
        ids.push(row("1", &format!("key_{n:02}"), "v", "").await);
    }
    let edited = ids[24];

    let response = app
        .post(format!("{LIST}/delete"))
        .from(format!("{LIST}?page=2&edit={edited}").as_str())
        .acting_as(&admin)
        .form([
            ("ids[]", ids[20].to_string().as_str()),
            ("edit", edited.to_string().as_str()),
            ("list[page]", "2"),
            ("list[per_page]", "20"),
        ])
        .await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect").to_string();
    assert!(
        location.contains("page=2") && location.contains(&format!("edit={edited}")),
        "{location}"
    );

    let rest: Vec<String> = ids[21..].iter().map(ToString::to_string).collect();
    let mut form: Vec<(&str, &str)> = rest.iter().map(|id| ("ids[]", id.as_str())).collect();
    form.extend([
        ("edit", rest[3].as_str()),
        ("list[page]", "2"),
        ("list[per_page]", "20"),
    ]);
    let response = app
        .post(format!("{LIST}/delete"))
        .from(format!("{LIST}?page=2&edit={edited}").as_str())
        .acting_as(&admin)
        .form(form)
        .await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect").to_string();
    assert!(location.contains("page=1") && !location.contains("edit="), "{location}");
}
