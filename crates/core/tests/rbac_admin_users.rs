//! Feature-Test: the Administrators screen — an administrator adds an account with roles and a password that meets
//! the admin policy, a blank password keeps the old one, and the guards hold: nobody deletes, locks or demotes their
//! own account, the site keeps an active administrator, and only an administrator touches an administrator.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-story US-RBAC-004
// @aidlc-adr ADR-rbac-permission-route-picker

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

const USERS: &str = "/gp247_admin/user";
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

/// The stored password hash and status of account `id`.
async fn hash_and_status(id: &str) -> (String, i32) {
    let hash = db::query!("SELECT password FROM gp247_admin_user WHERE id = {id}")
        .scalar::<String>()
        .await
        .expect("read password")
        .expect("account exists");
    let status = db::query!("SELECT status::int FROM gp247_admin_user WHERE id = {id}")
        .scalar::<i32>()
        .await
        .expect("read status")
        .expect("account exists");
    (hash, status)
}

/// The screen lists the accounts, marks the signed-in one and opens an account with its roles.
#[laravel::test(app = support::create)]
async fn the_administrators_screen_lists_accounts_and_opens_one(app: Application) {
    assert_test_database().await;
    let admin = owner().await;

    let page = app
        .get(format!("{USERS}?edit=AU-owner"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();

    assert_crate_page(&page, "core::rbac/Users", env!("CARGO_MANIFEST_DIR"));
    let administrator = role_id("administrator").await.to_string();
    page.equals("self", "AU-owner")
        .equals("editing.username", "owner")
        .equals("editing.active", true)
        .equals("editing.roleIds.0", administrator.as_str());
}

/// A new account with a role can open what the role grants; a weak password is refused.
#[laravel::test(app = support::create)]
async fn a_new_account_gets_its_roles_and_a_policy_password(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let view_all = role_id("view.all").await;

    app.post(USERS)
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "username": "reader", "email": "reader@example.test", "password": "short", "active": true }))
        .await
        .assert_invalid(&["password"]);
    app.post(USERS)
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "username": "OWNER", "email": "owner@example.test", "password": "Correct-Horse-9", "active": true }))
        .await
        .assert_invalid(&["username", "email"]);

    app.post(USERS)
        .acting_as(&admin)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "username": "reader",
            "email": "reader@example.test",
            "password": "Correct-Horse-9",
            "active": true,
            "role_ids": [view_all],
        }))
        .await
        .assert_redirect();

    let reader = AdminUser::query()
        .filter(AdminUser::username.eq("reader"))
        .first()
        .await
        .expect("read account")
        .expect("account created");
    assert_eq!(reader.name, "reader", "an empty name defaults to the username");
    app.get(SERVER_INFO).acting_as(&reader).await.assert_ok();
}

/// Id of a fresh permission `slug` that nobody holds yet.
async fn new_permission(slug: &str) -> i32 {
    db::query!(
        "INSERT INTO gp247_admin_permission (name, slug, http_uri) VALUES ({slug}, {slug}, 'GET::gp247_admin/server_info') RETURNING id"
    )
    .scalar::<i32>()
    .await
    .expect("insert permission")
    .expect("permission id")
}

/// Stored role slugs and direct permission ids of account `id`.
async fn grants(id: &str) -> (Vec<String>, Vec<i32>) {
    let roles = db::query!(
        "SELECT r.slug FROM gp247_admin_role_user ru JOIN gp247_admin_role r ON r.id = ru.role_id WHERE ru.user_id = {id} ORDER BY r.slug"
    )
    .select_as::<String>()
    .await
    .expect("read roles");
    let permissions = db::query!("SELECT permission_id FROM gp247_admin_user_permission WHERE user_id = {id}")
        .select_as::<i32>()
        .await
        .expect("read permissions");
    (roles, permissions)
}

/// Choosing the administrator role keeps only that role: the other roles and the direct permissions are dropped,
/// as they add nothing to full access and would linger if the role were later removed.
#[laravel::test(app = support::create)]
async fn choosing_administrator_keeps_only_that_role_and_drops_direct_permissions(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let administrator = role_id("administrator").await;
    let content = role_id("manager_content").await;
    let extra = new_permission("helpdesk").await;

    app.post(USERS)
        .acting_as(&admin)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "username": "deputy",
            "email": "deputy@example.test",
            "password": "Correct-Horse-9",
            "active": true,
            "role_ids": [content, administrator],
            "permission_ids": [extra],
        }))
        .await
        .assert_redirect();

    let deputy = AdminUser::query()
        .filter(AdminUser::username.eq("deputy"))
        .first()
        .await
        .expect("read account")
        .expect("account created");
    assert_eq!(grants(&deputy.id).await, (vec!["administrator".to_string()], vec![]));
}

/// Choosing the view-all role keeps only that role and drops the other roles and direct permissions.
#[laravel::test(app = support::create)]
async fn choosing_view_all_keeps_only_that_role_and_drops_direct_permissions(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let _clerk = support::staff("clerk").await;
    let view_all = role_id("view.all").await;
    let content = role_id("manager_content").await;
    let extra = new_permission("helpdesk").await;

    app.post(format!("{USERS}/AU-clerk"))
        .acting_as(&admin)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "name": "Clerk",
            "email": "clerk@example.test",
            "active": true,
            "role_ids": [content, view_all],
            "permission_ids": [extra],
        }))
        .await
        .assert_redirect();

    assert_eq!(grants("AU-clerk").await, (vec!["view.all".to_string()], vec![]));
}

/// With both administrator and view-all chosen, administrator wins.
#[laravel::test(app = support::create)]
async fn administrator_wins_over_view_all_when_both_are_chosen(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let _clerk = support::staff("clerk").await;
    let view_all = role_id("view.all").await;
    let administrator = role_id("administrator").await;

    app.post(format!("{USERS}/AU-clerk"))
        .acting_as(&admin)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "name": "Clerk",
            "email": "clerk@example.test",
            "active": true,
            "role_ids": [view_all, administrator],
        }))
        .await
        .assert_redirect();

    assert_eq!(grants("AU-clerk").await, (vec!["administrator".to_string()], vec![]));
}

/// Other roles combine freely with direct permissions.
#[laravel::test(app = support::create)]
async fn other_roles_keep_their_direct_permissions(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let _clerk = support::staff("clerk").await;
    let content = role_id("manager_content").await;
    let extra = new_permission("helpdesk").await;

    app.post(format!("{USERS}/AU-clerk"))
        .acting_as(&admin)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "name": "Clerk",
            "email": "clerk@example.test",
            "active": true,
            "role_ids": [content],
            "permission_ids": [extra],
        }))
        .await
        .assert_redirect();

    assert_eq!(
        grants("AU-clerk").await,
        (vec!["manager_content".to_string()], vec![extra])
    );
}

/// Saving with a blank password keeps the old one; a new one replaces it.
#[laravel::test(app = support::create)]
async fn a_blank_password_keeps_the_current_one(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let _clerk = support::staff("clerk").await;
    let (before, _) = hash_and_status("AU-clerk").await;

    app.post(format!("{USERS}/AU-clerk"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Clerk", "email": "clerk@example.test", "password": "", "active": true }))
        .await
        .assert_redirect();
    assert_eq!(hash_and_status("AU-clerk").await.0, before);

    app.post(format!("{USERS}/AU-clerk"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "name": "Clerk", "email": "clerk@example.test", "password": "Another-Horse-7", "active": true }))
        .await
        .assert_redirect();
    assert_ne!(hash_and_status("AU-clerk").await.0, before);
}

/// Nobody deletes, locks or demotes their own account.
#[laravel::test(app = support::create)]
async fn nobody_deletes_locks_or_demotes_their_own_account(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let second = support::staff("second").await;
    support::grant_role(&second, "administrator").await;
    let administrator = role_id("administrator").await;

    app.post(format!("{USERS}/delete"))
        .acting_as(&admin)
        .json(json!({ "ids": ["AU-owner"] }))
        .await
        .assert_invalid(&["ids"]);
    app.post(format!("{USERS}/AU-owner"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "email": "owner@example.test", "active": false, "role_ids": [administrator] }))
        .await
        .assert_invalid(&["active"]);
    app.post(format!("{USERS}/AU-owner"))
        .acting_as(&admin)
        .json(json!({ "current_password": "Correct-Horse-9", "email": "owner@example.test", "active": true, "role_ids": [] }))
        .await
        .assert_invalid(&["role_ids"]);
    assert_eq!(hash_and_status("AU-owner").await.1, 1);
}

/// The Administrators screen does not change one's own password: that takes the current password, on the screen made
/// for it. The other details of one's own account can be saved.
#[laravel::test(app = support::create)]
async fn nobody_sets_their_own_password_on_the_administrators_screen(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let administrator = role_id("administrator").await;
    let (before, _) = hash_and_status("AU-owner").await;
    let save = |password: &str| {
        json!({
            "name": "Site owner",
            "email": "owner@example.test",
            "password": password,
            "active": true,
            "role_ids": [administrator],
            "current_password": "Correct-Horse-9",
        })
    };

    app.post(format!("{USERS}/AU-owner"))
        .acting_as(&admin)
        .json(save("Another-Horse-7"))
        .await
        .assert_invalid(&["password"]);
    assert_eq!(hash_and_status("AU-owner").await.0, before);

    app.post(format!("{USERS}/AU-owner"))
        .acting_as(&admin)
        .json(save(""))
        .await
        .assert_redirect();
    let name = db::query!("SELECT name FROM gp247_admin_user WHERE id = 'AU-owner'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(name.as_deref(), Some("Site owner"));
    assert_eq!(hash_and_status("AU-owner").await.0, before);
}

/// The Administrators screen does not change the email of one's own account: a password reset link goes to that
/// address, so an open session would be enough to take the account over. Another administrator can change it.
#[laravel::test(app = support::create)]
async fn nobody_changes_their_own_email_on_the_administrators_screen(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let second = support::staff("second").await;
    support::grant_role(&second, "administrator").await;
    let administrator = role_id("administrator").await;
    let save = |name: &str, email: &str| json!({ "name": name, "email": email, "active": true, "role_ids": [administrator], "current_password": "Correct-Horse-9" });
    let stored = async || {
        db::query!("SELECT name || '/' || email FROM gp247_admin_user WHERE id = 'AU-owner'")
            .scalar::<String>()
            .await
            .unwrap()
            .expect("the owner's account")
    };

    app.post(format!("{USERS}/AU-owner"))
        .acting_as(&admin)
        .json(save("Taken over", "someone@else.test"))
        .await
        .assert_invalid(&["email"]);
    assert!(stored().await.ends_with("/owner@example.test"));

    app.post(format!("{USERS}/AU-owner"))
        .acting_as(&admin)
        .json(save("Site owner", " owner@example.test "))
        .await
        .assert_redirect();
    assert_eq!(stored().await, "Site owner/owner@example.test");

    app.post(format!("{USERS}/AU-owner"))
        .acting_as(&second)
        .json(save("Site owner", "new-owner@example.test"))
        .await
        .assert_redirect();
    assert_eq!(stored().await, "Site owner/new-owner@example.test");
}

/// The last active administrator cannot be locked or deleted.
#[laravel::test(app = support::create)]
async fn the_last_active_administrator_stays(app: Application) {
    assert_test_database().await;
    let _admin = owner().await;
    let manager = support::staff("manager").await;
    support::grant_role(&manager, "administrator").await;
    let administrator = role_id("administrator").await;

    app.post(format!("{USERS}/AU-owner"))
        .acting_as(&manager)
        .json(json!({ "current_password": "Correct-Horse-9", "email": "owner@example.test", "active": false, "role_ids": [administrator] }))
        .await
        .assert_redirect();
    app.post(format!("{USERS}/delete"))
        .acting_as(&manager)
        .json(json!({ "ids": ["AU-owner"] }))
        .await
        .assert_redirect();

    // The manager is now the only active administrator; another administrator may not remove them.
    let third = support::staff("third").await;
    support::grant_role(&third, "administrator").await;
    db::query!("UPDATE gp247_admin_user SET status = 0 WHERE id = 'AU-third'")
        .update()
        .await
        .expect("lock third");
    support::rbac_changed().await;
    app.post(format!("{USERS}/delete"))
        .acting_as(&manager)
        .json(json!({ "ids": ["AU-manager"] }))
        .await
        .assert_invalid(&["ids"]);
}

/// A staff member allowed on the screen reads it but changes no account, so they cannot raise anyone's access.
#[laravel::test(app = support::create)]
async fn a_staff_member_allowed_on_the_screen_changes_no_account(app: Application) {
    assert_test_database().await;
    let _admin = owner().await;
    let manager = support::staff("manager").await;
    support::grant_permission(&manager, "users.full", "ANY::gp247_admin/user,ANY::gp247_admin/user/*").await;
    let _clerk = support::staff("clerk").await;
    let administrator = role_id("administrator").await;

    let (owner_hash, _) = hash_and_status("AU-owner").await;

    app.get(USERS).acting_as(&manager).await.assert_ok();
    app.post(format!("{USERS}/AU-owner"))
        .acting_as(&manager)
        .json(json!({ "current_password": "Correct-Horse-9", "email": "owner@example.test", "password": "Taken-Over-55", "active": true, "role_ids": [administrator] }))
        .await
        .assert_forbidden();
    app.post(format!("{USERS}/AU-manager"))
        .acting_as(&manager)
        .json(json!({ "current_password": "Correct-Horse-9", "email": "manager@example.test", "active": true, "role_ids": [administrator] }))
        .await
        .assert_forbidden();
    app.post(USERS)
        .acting_as(&manager)
        .json(json!({ "current_password": "Correct-Horse-9", "username": "helper", "email": "helper@example.test", "password": "Correct-Horse-9", "active": true }))
        .await
        .assert_forbidden();
    app.post(format!("{USERS}/delete"))
        .acting_as(&manager)
        .json(json!({ "ids": ["AU-clerk"] }))
        .await
        .assert_forbidden();

    assert_eq!(hash_and_status("AU-owner").await.0, owner_hash);
    assert_eq!(hash_and_status("AU-clerk").await.1, 1);
    app.get(SERVER_INFO).acting_as(&manager).await.assert_forbidden();
}

/// Every admin page shares what the signed-in administrator may do, for hiding write buttons.
#[laravel::test(app = support::create)]
async fn admin_pages_share_what_the_administrator_may_do(app: Application) {
    assert_test_database().await;
    let _admin = owner().await;
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "users.view", "GET::gp247_admin/user").await;

    app.get(USERS)
        .acting_as(&clerk)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("auth.can.administrator", false)
        .equals("auth.can.viewAll", false)
        .equals("auth.can.rules.0", "GET::gp247_admin/user");
}

/// Adding or changing an account takes the administrator's own password again, so whoever only got hold of an open session
/// cannot make an administrator of their own or set somebody's password. Guessing is stopped after a few tries, shared with
/// the form that changes the password.
#[laravel::test(app = support::create)]
async fn an_account_is_saved_only_with_the_administrators_own_password(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let _clerk = support::staff("clerk").await;
    let administrator = role_id("administrator").await;
    let (before, _) = hash_and_status("AU-clerk").await;
    let add = |password: Option<&str>| {
        app.post(USERS).acting_as(&admin).json(json!({
            "username": "intruder",
            "email": "intruder@example.test",
            "password": "Correct-Horse-9",
            "active": true,
            "role_ids": [administrator],
            "current_password": password,
        }))
    };
    let change = |password: Option<&str>| {
        app.post(format!("{USERS}/AU-clerk")).acting_as(&admin).json(json!({
            "name": "Clerk",
            "email": "clerk@example.test",
            "password": "Another-Horse-7",
            "active": true,
            "role_ids": [administrator],
            "current_password": password,
        }))
    };

    add(None).await.assert_invalid(&["current_password"]);
    change(None).await.assert_invalid(&["current_password"]);
    for _ in 0..2 {
        add(Some("Not-the-password-1"))
            .await
            .assert_invalid(&["current_password"]);
        change(Some("Not-the-password-1"))
            .await
            .assert_invalid(&["current_password"]);
    }
    add(Some("Not-the-password-1")).await.assert_status(429);
    change(Some("Not-the-password-1")).await.assert_status(429);
    app.post("/gp247_admin/auth/change-password")
        .acting_as(&admin)
        .json(json!({ "current_password": "Not-the-password-2" }))
        .await
        .assert_status(429);

    let intruders = db::query!("SELECT COUNT(*) FROM gp247_admin_user WHERE username = 'intruder'")
        .scalar::<i64>()
        .await
        .expect("count the accounts");
    assert_eq!(intruders, Some(0), "an account was added without the password");
    assert_eq!(hash_and_status("AU-clerk").await.0, before);
    assert_eq!(grants("AU-clerk").await.0, Vec::<String>::new());
}
