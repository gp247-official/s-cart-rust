//! Feature-Test: a new site gets the default roles and permissions of S-Cart, seeding again never changes what
//! the owner edited, the first administrator account gets the administrator role and later accounts start
//! without rights until the owner gives them a role.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-story US-rbac-handler-authorization

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::Value;

const PROMPT: &str = "Password of the new administrator";
const PASSWORD: &str = "Correct-Horse-9";

/// Slugs of the roles `username` holds, sorted.
async fn roles_of(username: &str) -> Vec<String> {
    let joined = db::query!(
        "SELECT COALESCE(string_agg(r.slug, ',' ORDER BY r.slug), '') FROM gp247_admin_role r
         JOIN gp247_admin_role_user ru ON ru.role_id = r.id
         JOIN gp247_admin_user u ON u.id = ru.user_id
         WHERE u.username = {username}"
    )
    .scalar::<String>()
    .await
    .expect("roles")
    .unwrap_or_default();
    joined
        .split(',')
        .filter(|slug| !slug.is_empty())
        .map(str::to_string)
        .collect()
}

/// The one JSON envelope a `--json` run printed on stdout.
fn envelope(output: &str, command: &str) -> Value {
    let lines: Vec<&str> = output.lines().filter(|line| !line.trim().is_empty()).collect();
    assert_eq!(
        lines.len(),
        1,
        "expected exactly one JSON line on stdout, got: {output}"
    );
    let envelope: Value =
        serde_json::from_str(lines[0]).unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {output}"));
    assert_eq!(envelope["command"], command, "{envelope}");
    envelope
}

/// Number of rows of an RBAC table.
async fn count(table: &str) -> i64 {
    match table {
        "gp247_admin_role" => {
            db::query!("SELECT COUNT(*)::int8 FROM gp247_admin_role")
                .scalar::<i64>()
                .await
        }
        _ => {
            db::query!("SELECT COUNT(*)::int8 FROM gp247_admin_permission")
                .scalar::<i64>()
                .await
        }
    }
    .expect("count rows")
    .unwrap_or_default()
}

/// Number of rows in `gp247_admin_role_permission` for the content manager role.
async fn content_manager_grants() -> i64 {
    db::query!(
        "SELECT COUNT(*)::int8 FROM gp247_admin_role_permission rp
         JOIN gp247_admin_role r ON r.id = rp.role_id WHERE r.slug = 'manager_content'"
    )
    .scalar::<i64>()
    .await
    .expect("count grants")
    .unwrap_or_default()
}

/// Seeding adds the S-Cart defaults once; a second run adds nothing and keeps a grant the owner removed removed.
#[laravel::test(app = support::create)]
async fn seeding_adds_the_defaults_once_and_never_undoes_the_owners_edits(app: Application) {
    assert_test_database().await;

    app.command("gp247:seed-rbac").await.assert_successful();
    assert_eq!(count("gp247_admin_role").await, 3);
    assert_eq!(count("gp247_admin_permission").await, 4);
    assert_eq!(content_manager_grants().await, 4);
    let dashboard_uri = db::query!("SELECT http_uri FROM gp247_admin_permission WHERE slug = 'dashboard'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(dashboard_uri.as_deref(), Some("GET::gp247_admin"));

    db::query!(
        "DELETE FROM gp247_admin_role_permission WHERE role_id = (SELECT id FROM gp247_admin_role WHERE slug = 'manager_content')
         AND permission_id = (SELECT id FROM gp247_admin_permission WHERE slug = 'file.full')"
    )
    .update()
    .await
    .unwrap();
    app.command("gp247:seed-rbac").await.assert_successful();
    assert_eq!(count("gp247_admin_role").await, 3);
    assert_eq!(count("gp247_admin_permission").await, 4);

    assert_eq!(content_manager_grants().await, 3, "the removed grant stays removed");
}

/// The first account of a site gets the administrator role; the next one holds none until given one.
#[laravel::test(app = support::create)]
async fn the_first_account_becomes_administrator_and_later_ones_start_without_rights(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;

    app.command_args([
        "gp247:admin-create",
        "--username",
        "owner",
        "--email",
        "owner@example.test",
    ])
    .expects_password(PROMPT, PASSWORD)
    .await
    .assert_successful();
    app.command_args([
        "gp247:admin-create",
        "--username",
        "clerk",
        "--email",
        "clerk@example.test",
    ])
    .expects_password(PROMPT, PASSWORD)
    .await
    .assert_successful();

    assert_eq!(roles_of("owner").await, ["administrator"]);
    assert!(roles_of("clerk").await.is_empty());

    app.command_args(["gp247:admin-role", "clerk", "view.all"])
        .await
        .assert_successful();
    app.command_args(["gp247:admin-role", "clerk", "view.all"])
        .await
        .assert_successful();
    assert_eq!(
        roles_of("clerk").await,
        ["view.all"],
        "giving a role twice keeps one grant"
    );
}

/// An account created with `--role` gets that role, and an unknown role or account is refused.
#[laravel::test(app = support::create)]
async fn a_role_is_given_by_name_and_unknown_names_are_refused(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;

    app.command_args([
        "gp247:admin-create",
        "--username",
        "editor",
        "--email",
        "editor@example.test",
        "--role",
        "manager_content",
    ])
    .expects_password(PROMPT, PASSWORD)
    .await
    .assert_successful();
    assert_eq!(roles_of("editor").await, ["manager_content"]);

    app.command_args([
        "gp247:admin-create",
        "--username",
        "typo",
        "--email",
        "typo@example.test",
        "--role",
        "ghost",
    ])
    .await
    .assert_failed();
    let typo_accounts = db::query!("SELECT COUNT(*)::int8 FROM gp247_admin_user WHERE username = 'typo'")
        .scalar::<i64>()
        .await
        .expect("count accounts")
        .unwrap_or_default();
    assert_eq!(typo_accounts, 0, "an unknown role is refused before the account exists");

    app.command_args(["gp247:admin-role", "editor", "ghost"])
        .await
        .assert_failed();
    app.command_args(["gp247:admin-role", "nobody", "view.all"])
        .await
        .assert_failed();
    assert_eq!(roles_of("editor").await, ["manager_content"]);
}

/// Seeding from a script reports how many roles and permissions it added: all defaults first, none the second time.
#[laravel::test(app = support::create)]
async fn seeding_with_json_reports_how_many_roles_and_permissions_were_added(app: Application) {
    assert_test_database().await;

    let first = app.command_args(["gp247:seed-rbac", "--json"]).await;
    first.assert_successful();
    let first = envelope(first.output(), "gp247:seed-rbac");
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(first["data"]["roles"], 3, "{first}");
    assert_eq!(first["data"]["permissions"], 4, "{first}");

    let again = app.command_args(["gp247:seed-rbac", "--json"]).await;
    again.assert_successful();
    let again = envelope(again.output(), "gp247:seed-rbac");
    assert_eq!(again["data"]["roles"], 0, "{again}");
    assert_eq!(again["data"]["permissions"], 0, "{again}");
}

/// Giving a role from a script reports the grant, and an unknown account or role is refused with a stable code
/// without changing any role.
#[laravel::test(app = support::create)]
async fn giving_a_role_with_json_reports_the_grant_and_refuses_unknown_names_with_stable_codes(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    for (username, email) in [("owner", "owner@example.test"), ("clerk", "clerk@example.test")] {
        app.command_args(["gp247:admin-create", "--username", username, "--email", email])
            .expects_password(PROMPT, PASSWORD)
            .await
            .assert_successful();
    }

    let given = app
        .command_args(["gp247:admin-role", "clerk", "view.all", "--json"])
        .await;
    given.assert_successful();
    let given = envelope(given.output(), "gp247:admin-role");
    assert_eq!(given["ok"], true, "{given}");
    assert_eq!(given["data"]["username"], "clerk");
    assert_eq!(given["data"]["role"], "view.all");
    assert_eq!(given["data"]["added"], true);

    let again = app
        .command_args(["gp247:admin-role", "clerk", "view.all", "--json"])
        .await;
    again.assert_successful();
    assert_eq!(envelope(again.output(), "gp247:admin-role")["data"]["added"], false);

    let nobody = app
        .command_args(["gp247:admin-role", "nobody", "view.all", "--json"])
        .await;
    nobody.assert_exit_code(1);
    let nobody = envelope(nobody.output(), "gp247:admin-role");
    assert_eq!(nobody["ok"], false);
    assert_eq!(nobody["error"]["code"], "user_not_found", "{nobody}");

    let ghost = app.command_args(["gp247:admin-role", "clerk", "ghost", "--json"]).await;
    ghost.assert_exit_code(1);
    let ghost = envelope(ghost.output(), "gp247:admin-role");
    assert_eq!(ghost["error"]["code"], "invalid_input", "{ghost}");
    assert!(ghost["data"]["errors"]["role"].is_array(), "{ghost}");

    assert_eq!(roles_of("clerk").await, ["view.all"], "refused runs change no role");
}
