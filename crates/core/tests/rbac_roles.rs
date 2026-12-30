//! Feature-Test: the Roles screen — an administrator creates a role with permissions and members who gain the
//! access on their next request, built-in roles keep their slug and stay, and nobody but an administrator touches
//! the administrator role or leaves the site without an active administrator.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-permission-route-picker

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

const ROLES: &str = "/gp247_admin/role";
const SERVER_INFO: &str = "/gp247_admin/server_info";

/// An administrator account, with the default roles seeded.
async fn owner() -> AdminUser {
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;
    admin
}

/// Id of the role `slug`.
async fn role_id(slug: &str) -> i32 {
    db::query!("SELECT id FROM gp247_admin_role WHERE slug = {slug}")
        .scalar::<i32>()
        .await
        .expect("role id")
        .expect("role exists")
}

/// A permission granting `http_uri`, returning its id.
async fn permission(slug: &str, http_uri: &str) -> i32 {
    db::query!(
        "INSERT INTO gp247_admin_permission (name, slug, http_uri) VALUES ({slug}, {slug}, {http_uri}) RETURNING id"
    )
    .scalar::<i32>()
    .await
    .expect("insert permission")
    .expect("permission id")
}

/// The screen lists the roles and opens one with its permissions and members.
#[laravel::test(app = support::create)]
async fn the_roles_screen_lists_roles_and_opens_one_with_its_grants(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let administrator = role_id("administrator").await;

    let page = app
        .get(format!("{ROLES}?edit={administrator}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();

    assert_crate_page(&page, "core::rbac/Roles", env!("CARGO_MANIFEST_DIR"));
    page.has_count("rows.data", 3)
        .equals("editing.slug", "administrator")
        .equals("editing.builtIn", true)
        .equals("editing.userIds.0", "AU-owner");
}

/// A new role grants its permissions to its members on their very next request.
#[laravel::test(app = support::create)]
async fn a_new_role_grants_its_permissions_to_its_members_at_once(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let clerk = support::staff("clerk").await;
    let server_info = permission("server_info.view", "GET::gp247_admin/server_info").await;
    app.get(SERVER_INFO).acting_as(&clerk).await.assert_forbidden();

    app.post(ROLES)
        .acting_as(&admin)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "name": "Support desk",
            "slug": " Support_Desk ",
            "permission_ids": [server_info],
            "user_ids": ["AU-clerk"],
        }))
        .await
        .assert_redirect();

    let slug = db::query!("SELECT slug FROM gp247_admin_role WHERE name = 'Support desk'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(slug.as_deref(), Some("support_desk"), "slugs are stored lower-case");
    app.get(SERVER_INFO).acting_as(&clerk).await.assert_ok();
}

/// A name or slug already used, or a slug with spaces, is refused.
#[laravel::test(app = support::create)]
async fn a_used_name_or_a_malformed_slug_is_refused(app: Application) {
    assert_test_database().await;
    let admin = owner().await;

    app.post(ROLES)
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Readers", "slug": "has space" }))
        .await
        .assert_invalid(&["slug"]);
    app.post(ROLES)
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Administrator", "slug": "VIEW.ALL" }))
        .await
        .assert_invalid(&["name", "slug"]);
}

/// The built-in roles keep their slug and cannot be deleted.
#[laravel::test(app = support::create)]
async fn built_in_roles_keep_their_slug_and_cannot_be_deleted(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let view_all = role_id("view.all").await;
    let content = role_id("manager_content").await;

    app.post(format!("{ROLES}/{view_all}"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Readers", "slug": "readers" }))
        .await
        .assert_invalid(&["slug"]);
    app.post(format!("{ROLES}/delete"))
        .acting_as(&admin)
        .json(json!({ "ids": [content, view_all] }))
        .await
        .assert_invalid(&["ids"]);

    assert!(
        db::query!("SELECT id FROM gp247_admin_role WHERE slug = 'manager_content'")
            .scalar::<i32>()
            .await
            .unwrap()
            .is_some()
    );
    app.post(format!("{ROLES}/delete"))
        .acting_as(&admin)
        .json(json!({ "ids": [content] }))
        .await
        .assert_redirect();
    assert!(
        db::query!("SELECT id FROM gp247_admin_role WHERE slug = 'manager_content'")
            .scalar::<i32>()
            .await
            .unwrap()
            .is_none()
    );
}

/// A staff member allowed on the Roles screen reads it but changes nothing, so they cannot raise their own access.
#[laravel::test(app = support::create)]
async fn a_staff_member_allowed_on_the_roles_screen_only_reads_it(app: Application) {
    assert_test_database().await;
    let _admin = owner().await;
    let manager = support::staff("manager").await;
    support::grant_permission(&manager, "roles.full", "ANY::gp247_admin/role,ANY::gp247_admin/role/*").await;
    let administrator = role_id("administrator").await;
    let view_all = role_id("view.all").await;

    app.get(ROLES).acting_as(&manager).await.assert_ok();
    app.post(format!("{ROLES}/{administrator}"))
        .acting_as(&manager)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Administrator", "slug": "administrator", "user_ids": ["AU-owner", "AU-manager"] }))
        .await
        .assert_forbidden();
    app.post(format!("{ROLES}/{view_all}"))
        .acting_as(&manager)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "View all", "slug": "view.all", "user_ids": ["AU-manager"] }))
        .await
        .assert_forbidden();
    app.post(ROLES)
        .acting_as(&manager)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Helpers", "slug": "helpers", "user_ids": ["AU-manager"] }))
        .await
        .assert_forbidden();
    app.post(format!("{ROLES}/delete"))
        .acting_as(&manager)
        .json(json!({ "ids": [view_all] }))
        .await
        .assert_forbidden();
    assert!(
        db::query!("SELECT id FROM gp247_admin_role WHERE slug = 'helpers'")
            .scalar::<i32>()
            .await
            .unwrap()
            .is_none()
    );
    app.get(SERVER_INFO).acting_as(&manager).await.assert_forbidden();
}

/// The administrator role keeps at least one active member, and nobody removes themselves from it.
#[laravel::test(app = support::create)]
async fn the_administrator_role_keeps_an_active_member(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let administrator = role_id("administrator").await;

    app.post(format!("{ROLES}/{administrator}"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Administrator", "slug": "administrator", "user_ids": [] }))
        .await
        .assert_invalid(&["user_ids"]);
    let second = support::staff("second").await;
    support::grant_role(&second, "administrator").await;
    app.post(format!("{ROLES}/{administrator}"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Administrator", "slug": "administrator", "user_ids": ["AU-second"] }))
        .await
        .assert_invalid(&["user_ids"]);
    app.post(format!("{ROLES}/{administrator}"))
        .acting_as(&second)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Administrator", "slug": "administrator", "user_ids": ["AU-second"] }))
        .await
        .assert_redirect();
    app.get(SERVER_INFO).acting_as(&admin).await.assert_forbidden();
}

/// Adding or changing any role takes the administrator's own password again: a role decides who may do what, so an open
/// session alone neither raises an account nor widens what a role allows.
#[laravel::test(app = support::create)]
async fn a_role_is_saved_only_with_the_administrators_own_password(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let _clerk = support::staff("clerk").await;
    let administrator = role_id("administrator").await;
    let content = role_id("manager_content").await;
    let save = |url: String, name: &str, slug: &str, password: Option<&str>| {
        app.post(url).acting_as(&admin).json(json!({
            "name": name,
            "slug": slug,
            "user_ids": ["AU-owner", "AU-clerk"],
            "current_password": password,
        }))
    };
    let raise = |password| {
        save(
            format!("{ROLES}/{administrator}"),
            "Administrator",
            "administrator",
            password,
        )
    };
    let widen = |password| save(format!("{ROLES}/{content}"), "Content", "manager_content", password);
    let add = |password| save(ROLES.to_owned(), "Helpers", "helpers", password);
    let roles_of_the_clerk = async || {
        db::query!(
            "SELECT r.slug FROM gp247_admin_role_user m JOIN gp247_admin_role r ON r.id = m.role_id
             WHERE m.user_id = 'AU-clerk' ORDER BY r.slug"
        )
        .select_as::<String>()
        .await
        .expect("read the roles")
    };

    // Blank answers too: validation skips a rule on a field that holds nothing.
    for password in [None, Some(""), Some(" "), Some("\0"), Some("Not-the-password-1")] {
        raise(password).await.assert_invalid(&["current_password"]);
        laravel::cache::flush().await.expect("a minute later");
        widen(password).await.assert_invalid(&["current_password"]);
        add(password).await.assert_invalid(&["current_password"]);
        laravel::cache::flush().await.expect("a minute later");
    }
    assert!(roles_of_the_clerk().await.is_empty(), "saved without the password");
    assert_eq!(
        db::query!("SELECT COUNT(*) FROM gp247_admin_role WHERE slug = 'helpers'")
            .scalar::<i64>()
            .await
            .unwrap(),
        Some(0)
    );

    raise(Some("Correct-Horse-9")).await.assert_redirect();
    widen(Some("Correct-Horse-9")).await.assert_redirect();
    add(Some("Correct-Horse-9")).await.assert_redirect();
    assert_eq!(
        roles_of_the_clerk().await,
        ["administrator", "helpers", "manager_content"]
    );

    // Three saves, three guesses: the forms count together, and the right password does not get through any more.
    for _ in 0..3 {
        add(Some("Not-the-password-1"))
            .await
            .assert_invalid(&["current_password"]);
    }
    add(Some("Correct-Horse-9")).await.assert_status(429);
    widen(Some("Correct-Horse-9")).await.assert_status(429);
}
