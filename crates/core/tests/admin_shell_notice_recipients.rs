//! Feature-Test: something happened that administrators should know — whoever may open the record is told, once, and
//! nobody else; telling never stands in the way of what happened.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

mod support;

use std::sync::Arc;
use std::time::Duration;

use gp247_core::admin_shell::application::notices::{Notice, deliver, notify};
use gp247_core::admin_shell::domain::notice::NoticeText;
use gp247_core::admin_shell::{AdminUser, admin_slots, mount_admin};
use gp247_core::plugin_manager::application::events::{ExtensionChanged, announce_changed};
use gp247_core::rbac::domain::decision::AccessRequest;
use gp247_core::rbac::{ActionFence, FenceFuture, action_fences};
use gp247_core::testing::ConcurrentDatabase;
use gp247_core::testing::lost_connection::lose_connection_on_insert;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use serde_json::json;
use support::alerts::{Boiler, found, set_boiler, with_boiler};
use support::operations::administrator;

const USERS: &str = "/gp247_admin/user";

/// Every notice as `administrator: text`, in the order of their administrators.
async fn told() -> Vec<String> {
    db::query!("SELECT admin_id || ': ' || content FROM gp247_admin_notice ORDER BY admin_id, id")
        .select_as::<String>()
        .await
        .expect("read the notices")
}

/// The notices once there are `count`, which are written in the background.
async fn told_soon(count: usize) -> Vec<String> {
    for _ in 0..100 {
        if told().await.len() >= count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // WHY a little longer: one too many would come now.
    tokio::time::sleep(Duration::from_millis(60)).await;
    told().await
}

/// Something about the administrators screen.
fn about_accounts() -> Notice {
    Notice {
        kind: "Admin".into(),
        id: "AU-new".into(),
        text: NoticeText::new("k").with("name", "Ana"),
        author: None,
    }
}

/// A plugin keeping one administrator out of the administrators screen, as one for several stores would.
struct StoreFence;

impl ActionFence for StoreFence {
    fn veto<'a>(&'a self, admin: &'a AdminUser, request: &'a AccessRequest<'a>) -> FenceFuture<'a> {
        Box::pin(async move {
            let other_store = admin.username == "branch" && request.path.ends_with("/user");
            Ok(other_store.then(|| "store".to_string()))
        })
    }
}

/// The crate of that plugin.
struct FenceProvider;

impl ServiceProvider for FenceProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        action_fences(config).push(Arc::new(StoreFence));
    }
}

/// Test application with the plugin.
fn with_fence() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(FenceProvider);
        })
        .create()
}

/// Whoever may open the screen is told: by role or by a permission of their own. A locked account is not, nor one that a
/// plugin keeps out, although its role would do.
#[laravel::test(app = with_fence)]
async fn whoever_may_open_the_record_is_told(_app: Application) {
    administrator("owner").await;
    administrator("branch").await;
    let auditor = support::staff("auditor").await;
    support::grant_role(&auditor, "view.all").await;
    let clerk = support::staff("clerk").await;
    support::grant_permission(&clerk, "user.view", "GET::gp247_admin/user").await;
    support::staff("stranger").await;
    administrator("locked").await;
    db::query!("UPDATE gp247_admin_user SET status = 0 WHERE username = 'locked'")
        .update()
        .await
        .expect("lock the account");

    assert_eq!(deliver(&about_accounts()).await.expect("deliver"), 3);
    assert_eq!(
        told().await,
        [
            "AU-auditor: k::name__Ana",
            "AU-clerk: k::name__Ana",
            "AU-owner: k::name__Ana"
        ]
    );
}

/// A kind nobody declared is a mistake of the caller, and tells nobody.
#[laravel::test(app = support::create)]
async fn an_unknown_kind_tells_nobody(_app: Application) {
    administrator("owner").await;
    let notice = Notice {
        kind: "Cart".into(),
        ..about_accounts()
    };
    assert!(deliver(&notice).await.is_err());
    assert!(told().await.is_empty());
}

/// Creating and deleting an account is told to the other administrators, not to the one who did it.
#[laravel::test(app = support::create)]
async fn accounts_created_and_deleted_are_told_to_the_others(app: Application) {
    let owner = administrator("owner").await;
    administrator("partner").await;
    app.post(USERS)
        .acting_as(&owner)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "username": "reader", "name": "Rita", "email": "reader@example.test",
            "password": "Correct-Horse-9", "active": true,
        }))
        .await
        .assert_redirect();
    assert_eq!(
        told_soon(1).await,
        ["AU-partner: admin.notice.gp247_new_admin_add::name__Rita"]
    );
    let reader = db::query!("SELECT id FROM gp247_admin_user WHERE username = 'reader'")
        .scalar::<String>()
        .await
        .expect("read the account");
    app.post(format!("{USERS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [reader] }))
        .await
        .assert_redirect();
    assert_eq!(
        told_soon(2).await[1],
        "AU-partner: admin.notice.gp247_new_admin_delete::name__Rita"
    );
}

/// An account is created all the same when nobody can be told of it.
#[laravel::test(app = support::create)]
async fn a_notice_that_cannot_be_written_does_not_stop_the_change(app: Application) {
    let owner = administrator("owner").await;
    administrator("partner").await;
    db::query!("ALTER TABLE gp247_admin_notice RENAME TO gp247_admin_notice_gone")
        .update()
        .await
        .expect("move the table away");
    app.post(USERS)
        .acting_as(&owner)
        .json(json!({
            "current_password": "Correct-Horse-9",
            "username": "reader", "email": "reader@example.test", "password": "Correct-Horse-9", "active": true,
        }))
        .await
        .assert_redirect()
        .assert_valid(&["username"]);
    let created = db::query!("SELECT COUNT(*) FROM gp247_admin_user WHERE username = 'reader'")
        .scalar::<i64>()
        .await
        .expect("count the accounts");
    assert_eq!(created, Some(1));
}

/// A change made on the command line has no author: every administrator who may open the extension manager is told.
#[laravel::test(app = support::create)]
async fn a_changed_extension_is_told(_app: Application) {
    administrator("owner").await;
    support::staff("clerk").await;
    let change = |action: &str| ExtensionChanged {
        group: "Plugins".into(),
        key: "Banner".into(),
        action: action.into(),
        from_version: None,
        to_version: Some("1.0.0".into()),
    };
    announce_changed(change("approve")).await;
    announce_changed(change("service_down")).await;
    assert_eq!(
        told_soon(1).await,
        ["AU-owner: admin.notice.gp247_plugins_install::name__Banner"]
    );
}

/// A crate whose screen changes an extension.
struct SwitchProvider;

impl ServiceProvider for SwitchProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config).routes(["switch"]);
    }

    fn register(&self, app: &mut Registrar) {
        mount_admin(
            app,
            true,
            |_| {},
            |route| {
                route.post("/switch", async || {
                    announce_changed(ExtensionChanged {
                        group: "Templates".into(),
                        key: "Banner".into(),
                        action: "disable".into(),
                        from_version: Some("1.0.0".into()),
                        to_version: Some("1.0.0".into()),
                    })
                    .await;
                });
            },
        );
    }
}

/// Test application with that screen.
fn with_switch() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(SwitchProvider);
        })
        .create()
}

/// An extension changed on a screen is told to everybody but the administrator who did it.
#[laravel::test(app = with_switch)]
async fn whoever_changes_an_extension_is_not_told(app: Application) {
    let owner = administrator("owner").await;
    administrator("partner").await;
    app.post("/gp247_admin/switch").acting_as(&owner).await.assert_ok();
    assert_eq!(
        told_soon(1).await,
        ["AU-partner: admin.notice.gp247_templates_disable::name__Banner"]
    );
}

/// What a transaction undoes is not told.
#[laravel::test(app = support::create)]
async fn what_was_undone_is_not_told(_app: Application) {
    administrator("owner").await;
    let undone: laravel::Result<()> = db::transaction(async |_| {
        notify(about_accounts());
        Err(laravel::Error::msg("undone"))
    })
    .await;
    assert!(undone.is_err());
    assert!(told_soon(1).await.is_empty());
    db::transaction(async |_| {
        notify(about_accounts());
        Ok(())
    })
    .await
    .expect("commit");
    assert_eq!(told_soon(1).await.len(), 1);
}

/// An alert that became critical is told once, to administrators only, with its explanation for want of a translation.
#[laravel::test(app = with_boiler)]
async fn a_critical_alert_is_told_once_to_administrators(app: Application) {
    let owner = administrator("owner").await;
    let auditor = support::staff("auditor").await;
    support::grant_role(&auditor, "view.all").await;
    set_boiler(Boiler::Leaking);
    for _ in 0..3 {
        found("test_boiler").await;
    }
    let about: Vec<String> = told_soon(1)
        .await
        .into_iter()
        .filter(|row| row.contains("test_boiler"))
        .collect();
    assert_eq!(about.len(), 1, "{about:?}");
    assert!(about[0].starts_with("AU-owner: "), "{about:?}");
    app.get("/gp247_admin/notice/latest")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_see("the boiler leaks");
}

/// A notice whose write loses the database connection is not written again, so nobody finds it twice in the bell.
#[laravel::test(app = support::create_concurrent)]
async fn a_notice_is_not_sent_twice_when_the_database_connection_is_lost(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    let clean = async || {
        db::query!("DELETE FROM gp247_admin_notice WHERE admin_id = 'AU-cutoff'")
            .delete()
            .await
            .expect("remove the notices of the run");
        db::query!("DELETE FROM gp247_admin_role_user WHERE user_id = 'AU-cutoff'")
            .delete()
            .await
            .expect("remove the role of the run");
        db::query!("DELETE FROM gp247_admin_user WHERE id = 'AU-cutoff'")
            .delete()
            .await
            .expect("remove the account of the run");
    };
    clean().await;
    administrator("cutoff").await;
    let lost = lose_connection_on_insert("gp247_admin_notice", async || deliver(&about_accounts()).await).await;
    let told = told().await;
    clean().await;
    assert!(lost.answer.is_err(), "{lost:?}");
    assert_eq!(lost.attempts, 1);
    assert!(told.is_empty(), "{told:?}");
}
