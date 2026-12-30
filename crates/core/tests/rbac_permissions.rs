//! Feature-Test: the Permissions screen — an administrator builds a permission from the admin paths the installed
//! crates declared (plus custom entries), a malformed entry is refused, and deleting a permission closes the access
//! it granted on the next request.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-story US-RBAC-001
// @aidlc-adr ADR-rbac-permission-route-picker

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

const PERMISSIONS: &str = "/gp247_admin/permission";
const SERVER_INFO: &str = "/gp247_admin/server_info";

/// An administrator account, with the default roles seeded.
async fn owner() -> AdminUser {
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;
    admin
}

/// The stored `http_uri` of the permission `slug`.
async fn stored_entries(slug: &str) -> Option<String> {
    db::query!("SELECT http_uri FROM gp247_admin_permission WHERE slug = {slug}")
        .scalar::<String>()
        .await
        .expect("read permission")
}

/// Id of the permission `slug`.
async fn permission_id(slug: &str) -> i32 {
    db::query!("SELECT id FROM gp247_admin_permission WHERE slug = {slug}")
        .scalar::<i32>()
        .await
        .expect("permission id")
        .expect("permission exists")
}

/// The screen offers the declared admin paths as GET and ANY entries and opens a permission split into picked and
/// custom entries.
#[laravel::test(app = support::create)]
async fn the_permissions_screen_offers_declared_paths_and_keeps_custom_entries(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "mixed", "GET::gp247_admin/role,POST::gp247_admin/legacy-tool").await;
    let mixed = permission_id("mixed").await;

    let page = app
        .get(format!("{PERMISSIONS}?edit={mixed}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();

    assert_crate_page(&page, "core::rbac/Permissions", env!("CARGO_MANIFEST_DIR"));
    let routes = page.prop("routes").expect("routes prop");
    let values: Vec<&str> = routes
        .as_array()
        .expect("routes")
        .iter()
        .filter_map(|entry| entry["value"].as_str())
        .collect();
    assert!(values.contains(&"GET::gp247_admin/role"), "{values:?}");
    assert!(values.contains(&"ANY::gp247_admin/role/*"), "{values:?}");
    page.equals("editing.picked.0", "GET::gp247_admin/role")
        .equals("editing.custom.0", "POST::gp247_admin/legacy-tool");
}

/// A new permission stores its entries normalised and grants them to a role member at once.
#[laravel::test(app = support::create)]
async fn a_new_permission_stores_its_entries_normalised(app: Application) {
    assert_test_database().await;
    let admin = owner().await;

    app.post(PERMISSIONS)
        .acting_as(&admin)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "name": "Server info",
            "slug": "Server_Info.View",
            "http_uri": ["get::/gp247_admin/server_info/", " ANY::gp247_admin/role/* "],
        }))
        .await
        .assert_redirect();

    assert_eq!(
        stored_entries("server_info.view").await.as_deref(),
        Some("GET::gp247_admin/server_info,ANY::gp247_admin/role/*")
    );
}

/// An entry without a method, with an unknown method or a path outside the admin is refused, and nothing is stored.
#[laravel::test(app = support::create)]
async fn a_malformed_entry_is_refused(app: Application) {
    assert_test_database().await;
    let admin = owner().await;

    for entry in ["gp247_admin/role", "FETCH::gp247_admin/role", "GET::"] {
        app.post(PERMISSIONS)
            .acting_as(&admin)
            .json(json!({ "current_password": "Correct-Horse-9", "name": "Broken", "slug": "broken", "http_uri": [entry] }))
            .await
            .assert_invalid(&["http_uri"]);
    }
    assert!(stored_entries("broken").await.is_none());
}

/// Requests are checked as GET (reads) or POST (writes) only, so an entry naming any other method would never grant
/// anything; saving it is refused rather than leaving the administrator believing it works.
#[laravel::test(app = support::create)]
async fn an_entry_naming_a_method_that_never_grants_is_refused(app: Application) {
    assert_test_database().await;
    let admin = owner().await;

    for method in ["HEAD", "PUT", "PATCH", "DELETE", "OPTIONS"] {
        let entry = format!("{method}::gp247_admin/role");
        app.post(PERMISSIONS)
            .acting_as(&admin)
            .json(json!({ "current_password": "Correct-Horse-9", "name": "Dead", "slug": "dead", "http_uri": ["GET::gp247_admin/role", entry] }))
            .await
            .assert_invalid(&["http_uri"]);
    }
    assert!(stored_entries("dead").await.is_none());
}

/// Editing a permission changes what its holders may open on their next request.
#[laravel::test(app = support::create)]
async fn editing_a_permission_changes_access_at_once(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "helpdesk", "GET::gp247_admin/role").await;
    let helpdesk = permission_id("helpdesk").await;
    app.get(SERVER_INFO).acting_as(&clerk).await.assert_forbidden();

    app.post(format!("{PERMISSIONS}/{helpdesk}"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Helpdesk", "slug": "helpdesk", "http_uri": ["GET::gp247_admin/server_info"] }))
        .await
        .assert_redirect();

    app.get(SERVER_INFO).acting_as(&clerk).await.assert_ok();
}

/// Deleting a permission removes its grants and closes the access it gave.
#[laravel::test(app = support::create)]
async fn deleting_a_permission_closes_its_access(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "server_info.view", "GET::gp247_admin/server_info").await;
    let server_info = permission_id("server_info.view").await;
    app.get(SERVER_INFO).acting_as(&clerk).await.assert_ok();

    app.post(format!("{PERMISSIONS}/delete"))
        .acting_as(&admin)
        .json(json!({ "ids": [server_info] }))
        .await
        .assert_redirect();

    let grants = db::query!("SELECT COUNT(*) FROM gp247_admin_user_permission WHERE permission_id = {server_info}")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(grants, Some(0));
    app.get(SERVER_INFO).acting_as(&clerk).await.assert_forbidden();
}

/// A staff member allowed on the Permissions and Roles screens cannot widen their own access.
#[laravel::test(app = support::create)]
async fn a_staff_member_allowed_on_the_screen_cannot_widen_their_access(app: Application) {
    assert_test_database().await;
    let _admin = owner().await;
    let manager = support::staff("manager").await;
    support::grant_permission(
        &manager,
        "rbac.full",
        "ANY::gp247_admin/permission,ANY::gp247_admin/permission/*,ANY::gp247_admin/role,ANY::gp247_admin/role/*",
    )
    .await;
    let own = permission_id("rbac.full").await;

    app.get(PERMISSIONS).acting_as(&manager).await.assert_ok();
    app.post(PERMISSIONS)
        .acting_as(&manager)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Everything", "slug": "everything", "http_uri": ["ANY::gp247_admin/*"] }))
        .await
        .assert_forbidden();
    app.post(format!("{PERMISSIONS}/{own}"))
        .acting_as(&manager)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "rbac.full", "slug": "rbac.full", "http_uri": ["ANY::gp247_admin/*"] }))
        .await
        .assert_forbidden();
    app.post(format!("{PERMISSIONS}/delete"))
        .acting_as(&manager)
        .json(json!({ "ids": [own] }))
        .await
        .assert_forbidden();

    assert!(stored_entries("everything").await.is_none());
    app.get(SERVER_INFO).acting_as(&manager).await.assert_forbidden();
}

/// A staff member who may only read the screen cannot add a permission.
#[laravel::test(app = support::create)]
async fn a_reader_cannot_add_a_permission(app: Application) {
    assert_test_database().await;
    let _admin = owner().await;
    let reader = support::staff("reader").await;
    support::grant_role(&reader, "view.all").await;

    app.get(PERMISSIONS).acting_as(&reader).await.assert_ok();
    app.post(PERMISSIONS)
        .acting_as(&reader)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Mine", "slug": "mine", "http_uri": ["ANY::gp247_admin/*"] }))
        .await
        .assert_forbidden();
    assert!(stored_entries("mine").await.is_none());
}

/// Adding or changing a permission takes the administrator's own password again: it widens what everybody who holds it may
/// open, so an open session alone must not be enough.
#[laravel::test(app = support::create)]
async fn a_permission_is_saved_only_with_the_administrators_own_password(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "helpdesk", "GET::gp247_admin/role").await;
    let helpdesk = permission_id("helpdesk").await;
    let save = |url: String, slug: &str, password: Option<&str>| {
        app.post(url).acting_as(&admin).json(json!({
            "name": slug,
            "slug": slug,
            "http_uri": ["GET::gp247_admin/server_info"],
            "current_password": password,
        }))
    };
    let widen = |password| save(format!("{PERMISSIONS}/{helpdesk}"), "helpdesk", password);
    let add = |password| save(PERMISSIONS.to_owned(), "reports", password);

    // Blank answers too: validation skips a rule on a field that holds nothing.
    for password in [None, Some(""), Some(" "), Some("\0"), Some("Not-the-password-1")] {
        widen(password).await.assert_invalid(&["current_password"]);
        add(password).await.assert_invalid(&["current_password"]);
        laravel::cache::flush().await.expect("a minute later");
    }
    assert_eq!(stored_entries("reports").await, None);
    app.get(SERVER_INFO).acting_as(&clerk).await.assert_forbidden();

    widen(Some("Correct-Horse-9")).await.assert_redirect();
    add(Some("Correct-Horse-9")).await.assert_redirect();
    app.get(SERVER_INFO).acting_as(&clerk).await.assert_ok();
    assert!(stored_entries("reports").await.is_some());

    // Two saves, four guesses: both forms and the one of the roles count together, and the right password does not get
    // through any more.
    for _ in 0..3 {
        add(Some("Not-the-password-1"))
            .await
            .assert_invalid(&["current_password"]);
    }
    save("/gp247_admin/role".to_owned(), "helpers", Some("Not-the-password-1"))
        .await
        .assert_invalid(&["current_password"]);
    add(Some("Correct-Horse-9")).await.assert_status(429);
    widen(Some("Correct-Horse-9")).await.assert_status(429);
}
