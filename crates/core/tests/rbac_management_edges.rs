//! Feature-Test: edges of the Roles, Permissions and Administrators screens — searching, a bookmarked record that
//! no longer exists, saving an unknown record, malformed or taken fields — and the service guards holding even when
//! called without the screens (which only administrators may write through).
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-permission-route-picker

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::rbac::application::manage::Actor;
use gp247_core::rbac::application::{admin_users, roles};
use gp247_core::rbac::domain::guard::GuardError;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

const ROLES: &str = "/gp247_admin/role";
const PERMISSIONS: &str = "/gp247_admin/permission";
const USERS: &str = "/gp247_admin/user";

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

/// Each screen narrows its list by keyword and says when the record named in the address is gone.
#[laravel::test(app = support::create)]
async fn each_screen_searches_and_reports_a_record_that_is_gone(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let _clerk = support::staff("clerk").await;

    app.get(format!("{ROLES}?q=view&edit=999999"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("rows.data", 1)
        .equals("rows.data.0.slug", "view.all")
        .equals("editMissing", true);
    app.get(format!("{PERMISSIONS}?q=no-such-entry&edit=999999"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("rows.data", 0)
        .equals("editMissing", true);
    app.get(format!("{USERS}?q=clerk&edit=AU-gone"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("rows.data", 1)
        .equals("rows.data.0.username", "clerk")
        .equals("editMissing", true);
}

/// Saving a role, permission or account that does not exist finds nothing.
#[laravel::test(app = support::create)]
async fn saving_an_unknown_record_finds_nothing(app: Application) {
    assert_test_database().await;
    let admin = owner().await;

    app.post(format!("{ROLES}/999999"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Ghost", "slug": "ghost" }))
        .await
        .assert_not_found();
    app.post(format!("{PERMISSIONS}/999999"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Ghost", "slug": "ghost", "http_uri": [] }))
        .await
        .assert_not_found();
    app.post(format!("{USERS}/AU-gone"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "email": "gone@example.test", "active": true }))
        .await
        .assert_not_found();
}

/// Edits with an empty, taken or unknown field are refused and nothing changes.
#[laravel::test(app = support::create)]
async fn edits_with_bad_fields_are_refused(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let _clerk = support::staff("clerk").await;
    let content = role_id("manager_content").await;
    support::grant_permission(&admin, "first", "GET::gp247_admin/role").await;
    support::grant_permission(&admin, "second", "GET::gp247_admin/user").await;
    let second = db::query!("SELECT id FROM gp247_admin_permission WHERE slug = 'second'")
        .scalar::<i32>()
        .await
        .unwrap()
        .unwrap();

    app.post(format!("{ROLES}/{content}"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Content", "slug": "manager_content", "permission_ids": [999999], "user_ids": ["AU-gone"] }))
        .await
        .assert_invalid(&["permission_ids", "user_ids"]);
    app.post(format!("{ROLES}/{content}"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Administrator", "slug": "manager_content" }))
        .await
        .assert_invalid(&["name"]);
    app.post(format!("{PERMISSIONS}/{second}"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Second", "slug": "bad slug", "http_uri": [] }))
        .await
        .assert_invalid(&["slug"]);
    app.post(format!("{PERMISSIONS}/{second}"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Second", "slug": "first", "http_uri": [] }))
        .await
        .assert_invalid(&["slug"]);
    app.post(format!("{USERS}/AU-clerk"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "email": "owner@example.test", "active": true }))
        .await
        .assert_invalid(&["email"]);

    let name = db::query!("SELECT name FROM gp247_admin_role WHERE id = {content}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_ne!(name.as_deref(), Some("Administrator"));
}

/// A new account with a malformed login, email, name or unknown grants is refused; a locked one starts locked.
#[laravel::test(app = support::create)]
async fn a_malformed_account_is_refused_and_a_locked_one_starts_locked(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let granted = db::query!("SELECT id FROM gp247_admin_permission ORDER BY id LIMIT 1")
        .scalar::<i32>()
        .await
        .unwrap()
        .expect("a seeded permission");

    app.post(USERS)
        .acting_as(&admin)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "username": "a b",
            "name": "x".repeat(101),
            "email": "not-an-email",
            "password": "Correct-Horse-9",
            "active": true,
            "role_ids": [999999],
            "permission_ids": [999999],
        }))
        .await
        .assert_invalid(&["username", "name", "email", "role_ids", "permission_ids"]);

    app.post(USERS)
        .acting_as(&admin)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "username": "sleeper",
            "email": "sleeper@example.test",
            "password": "Correct-Horse-9",
            "active": false,
            "permission_ids": [granted],
        }))
        .await
        .assert_redirect();
    let direct = db::query!("SELECT COUNT(*) FROM gp247_admin_user_permission p JOIN gp247_admin_user u ON u.id = p.user_id WHERE u.username = 'sleeper'")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(direct, Some(1), "direct permissions are granted with the account");
    let status = db::query!("SELECT status::int FROM gp247_admin_user WHERE username = 'sleeper'")
        .scalar::<i32>()
        .await
        .unwrap();
    assert_eq!(status, Some(0), "a locked account starts locked");
}

/// The services refuse a non-administrator touching the administrator role or its holders even when called
/// directly, and an empty deletion deletes nothing.
#[laravel::test(app = support::create)]
async fn the_services_keep_their_guards_without_the_screens(_app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let _clerk = support::staff("clerk").await;
    let administrator = role_id("administrator").await;
    let staff = Actor {
        id: "AU-clerk".into(),
        administrator: false,
    };
    let refused_with = |problems: Vec<gp247_core::rbac::domain::forms::FormProblem>| {
        problems.iter().any(|problem| {
            matches!(
                problem.rule,
                gp247_core::rbac::domain::forms::FormRule::Guard(GuardError::AdministratorOnly)
            )
        })
    };

    let role = roles::RoleInput {
        name: "Administrator".into(),
        slug: "administrator".into(),
        permission_ids: vec![],
        user_ids: vec!["AU-owner".into(), "AU-clerk".into()],
    };
    assert!(refused_with(
        roles::update(&staff, administrator, &role).await.unwrap().unwrap_err()
    ));
    let copy = roles::RoleInput {
        name: "Second administrator".into(),
        slug: "administrator".into(),
        ..role
    };
    assert!(roles::create(&staff, &copy).await.unwrap().is_err());

    let account = admin_users::UserInput {
        username: "helper".into(),
        name: String::new(),
        email: "helper@example.test".into(),
        password: Some(laravel::hash::Password::from("Correct-Horse-9".to_string())),
        active: true,
        role_ids: vec![administrator],
        permission_ids: vec![],
    };
    assert!(refused_with(
        admin_users::create(&staff, &account).await.unwrap().unwrap_err()
    ));
    let owner_change = admin_users::UserInput {
        email: admin.email.clone(),
        password: None,
        role_ids: vec![administrator],
        ..account
    };
    assert!(refused_with(
        admin_users::update(&staff, "AU-owner", &owner_change)
            .await
            .unwrap()
            .unwrap_err()
    ));
    assert_eq!(
        admin_users::delete(&staff, &["AU-owner".into()]).await.unwrap(),
        Err(GuardError::AdministratorOnly)
    );

    assert_eq!(roles::delete(&[]).await.unwrap(), Ok(0));
    assert_eq!(roles::delete(&[999_999]).await.unwrap(), Ok(0));
    assert_eq!(
        gp247_core::rbac::application::permissions::delete(&[]).await.unwrap(),
        0
    );
    assert_eq!(
        gp247_core::rbac::application::permissions::delete(&[999_999])
            .await
            .unwrap(),
        0
    );
    assert_eq!(admin_users::delete(&staff, &[]).await.unwrap(), Ok(0));
}

/// Deleting several records at once keeps the record still open and the list state; a new record hidden by the
/// keyword opens with the keyword dropped.
#[laravel::test(app = support::create)]
async fn deleting_several_records_keeps_the_open_one_and_the_list(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    for (name, slug) in [("Alpha", "alpha"), ("Beta", "beta"), ("Gamma", "gamma")] {
        app.post(ROLES)
            .acting_as(&admin)
            .json(json!({ "current_password": "Correct-Horse-9", "name": name, "slug": slug, "list": { "q": "no-match", "page": 3 } }))
            .await
            .assert_redirect();
    }
    let (alpha, beta, gamma) = (role_id("alpha").await, role_id("beta").await, role_id("gamma").await);
    app.post(format!("{ROLES}/delete"))
        .acting_as(&admin)
        .json(json!({ "ids": [alpha, beta], "edit": gamma, "list": { "q": "a", "page": 9 } }))
        .await
        .assert_redirect();
    assert!(
        db::query!("SELECT id FROM gp247_admin_role WHERE slug IN ('alpha', 'beta')")
            .scalar::<i32>()
            .await
            .unwrap()
            .is_none()
    );

    for slug in ["one", "two", "three"] {
        app.post(PERMISSIONS)
            .acting_as(&admin)
            .json(json!({ "current_password": "Correct-Horse-9", "name": slug, "slug": slug, "http_uri": ["GET::gp247_admin/role"], "list": { "q": "no-match" } }))
            .await
            .assert_redirect();
    }
    let ids: Vec<i32> =
        db::query!("SELECT id FROM gp247_admin_permission WHERE slug IN ('one', 'two', 'three') ORDER BY slug")
            .select_as::<i32>()
            .await
            .unwrap();
    app.post(format!("{PERMISSIONS}/delete"))
        .acting_as(&admin)
        .json(json!({ "ids": [ids[0], ids[1]], "edit": ids[2], "list": { "q": "t", "page": 9 } }))
        .await
        .assert_redirect();

    // The forms that ask for the password share six tries a minute.
    laravel::cache::flush().await.expect("a minute later");
    for name in ["ann", "bob", "cid"] {
        app.post(USERS)
            .acting_as(&admin)
            .json(json!({
            "current_password": "Correct-Horse-9",
                "username": name,
                "email": format!("{name}@example.test"),
                "password": "Correct-Horse-9",
                "active": true,
                "list": { "q": "no-match" },
            }))
            .await
            .assert_redirect();
    }
    let ann = db::query!("SELECT id FROM gp247_admin_user WHERE username = 'ann'")
        .scalar::<String>()
        .await
        .unwrap()
        .unwrap();
    let bob = db::query!("SELECT id FROM gp247_admin_user WHERE username = 'bob'")
        .scalar::<String>()
        .await
        .unwrap()
        .unwrap();
    let cid = db::query!("SELECT id FROM gp247_admin_user WHERE username = 'cid'")
        .scalar::<String>()
        .await
        .unwrap()
        .unwrap();
    app.post(format!("{USERS}/delete"))
        .acting_as(&admin)
        .json(json!({ "ids": [ann, bob], "edit": cid, "list": { "q": "c", "page": 9 } }))
        .await
        .assert_redirect();
    let left = db::query!("SELECT COUNT(*) FROM gp247_admin_user WHERE username IN ('ann', 'bob', 'cid')")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(left, Some(1));
}
