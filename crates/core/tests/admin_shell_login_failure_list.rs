//! Feature-Test: administrators — and nobody else — look through the failed sign-ins and choose which groups of
//! accounts are recorded.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-login-failure-list
// @aidlc-adr ADR-admin-shell-operation-log-middleware

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::admin_shell::application::login_failures::audiences;
use gp247_core::testing::assert_crate_page;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::operations::{LOGIN_FAILURES, administrator};

/// Inserts a failed sign-in of `day` (`YYYY-MM-DD`).
async fn failure(audience: &str, identity: &str, ip: &str, day: &str) {
    db::query!(
        "INSERT INTO gp247_admin_login_failure (audience, channel, identity, reason, ip, created_at)
         VALUES ({audience}, 'web', {identity}, 'invalid_credentials', {ip}, CAST({day} AS timestamp) + interval '23 hours')"
    )
    .insert()
    .await
    .expect("insert a failure");
}

/// Names typed of the listed rows for the query string `query`.
async fn listed(app: &Application, admin: &AdminUser, query: &str) -> Vec<String> {
    let page = app
        .get(format!("{LOGIN_FAILURES}?{query}"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.prop("rows.data")
        .and_then(serde_json::Value::as_array)
        .expect("rows")
        .iter()
        .map(|row| row["identity"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Each filter narrows the list; a value that cannot be read is left out instead of failing the page.
#[laravel::test(app = support::create)]
async fn failures_are_filtered_newest_first(app: Application) {
    let admin = administrator("owner").await;
    failure("admin", "owner", "198.51.100.1", "2026-12-01").await;
    failure("customer", "ann@example.test", "198.51.100.2", "2026-12-02").await;
    failure("admin", "100%_sure", "203.0.113.5", "2026-12-03").await;
    assert_eq!(
        listed(&app, &admin, "").await,
        ["100%_sure", "ann@example.test", "owner"]
    );
    assert_eq!(listed(&app, &admin, "audience=customer").await, ["ann@example.test"]);
    assert_eq!(listed(&app, &admin, "ip=198.51").await, ["ann@example.test", "owner"]);
    assert_eq!(listed(&app, &admin, "identity=%25_").await, ["100%_sure"]);
    assert_eq!(
        listed(&app, &admin, "from=2026-12-02&to=2026-12-02").await,
        ["ann@example.test"]
    );
    assert_eq!(listed(&app, &admin, "from=yesterday&page=0").await.len(), 3);
    let page = app
        .get(LOGIN_FAILURES)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_crate_page(&page, "core::security/LoginFailures", env!("CARGO_MANIFEST_DIR"));
    page.equals("keepDays", 30)
        .equals("audiences.0.key", "admin")
        .equals("audiences.0.recorded", true);
}

/// Every permission there is does not open the screen: only the administrator role does.
#[laravel::test(app = support::create)]
async fn only_administrators_open_or_save_the_screen(app: Application) {
    administrator("owner").await;
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "everything", "ANY::gp247_admin/*").await;
    let auditor = support::staff("auditor").await;
    support::grant_role(&auditor, "view.all").await;
    for user in [&clerk, &auditor] {
        app.get(LOGIN_FAILURES).acting_as(user).await.assert_forbidden();
        app.post(LOGIN_FAILURES)
            .acting_as(user)
            .json(json!({ "audiences": [] }))
            .await
            .assert_forbidden();
    }
    assert!(audiences().await.unwrap().contains("admin"));
}

/// The owner chooses the groups; a group the site does not have changes nothing.
#[laravel::test(app = support::create)]
async fn the_owner_chooses_which_groups_are_recorded(app: Application) {
    let admin = administrator("owner").await;
    let save = async |groups: serde_json::Value| {
        app.post(LOGIN_FAILURES)
            .acting_as(&admin)
            .from(LOGIN_FAILURES)
            .json(json!({ "audiences": groups }))
            .await
    };
    save(json!([])).await.assert_redirect_to(LOGIN_FAILURES);
    assert!(audiences().await.unwrap().is_empty());
    save(json!(["admin"])).await.assert_redirect_to(LOGIN_FAILURES);
    assert!(audiences().await.unwrap().contains("admin"));
    save(json!(["admin", "martians"])).await;
    assert_eq!(audiences().await.unwrap().len(), 1);
}
