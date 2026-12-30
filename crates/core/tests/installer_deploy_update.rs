//! Feature-Test: after a new version the owner runs `gp247:update`; it brings what the version adds and keeps what the
//! owner changed.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-adr ADR-installer-deploy-in-process-migration-lock
// @aidlc-adr ADR-installer-deploy-install-step-registry

mod support;

use gp247_core::installer_deploy::application::update::{QUEUE_RESTART_KEY, SiteUpdating};
use laravel::db;
use laravel::event::Event;
use laravel::testing::prelude::*;
use support::install::{configured, fingerprint, install, rows, run, server, text};

/// A label the new version brings is added, one the owner rewrote stays, and a second update changes nothing.
#[laravel::test(app = configured)]
async fn an_update_adds_what_is_new_and_keeps_what_the_owner_changed(app: Application) {
    install(&app).await;
    db::query!("DELETE FROM gp247_languages WHERE code = 'admin.page_expired'")
        .update()
        .await
        .expect("older site");
    db::query!("UPDATE gp247_languages SET text = 'My shop' WHERE code = 'front.welcome_message'")
        .update()
        .await
        .expect("owner's text");
    let updated = run(&app, &["gp247:update"]).await;
    assert_eq!(updated["ok"], true, "{updated}");
    assert_eq!(
        updated["data"]["steps"],
        serde_json::json!([{ "name": "core.languages", "added": 3 }])
    );
    assert!(
        text("gp247_languages", "text", "code", "admin.page_expired")
            .await
            .is_some()
    );
    assert_eq!(
        text("gp247_languages", "text", "code", "front.welcome_message")
            .await
            .as_deref(),
        Some("My shop")
    );

    let before = fingerprint().await;
    let again = run(&app, &["gp247:update"]).await;
    for list in ["migrations", "steps", "extensions"] {
        assert_eq!(again["data"][list].as_array().map(Vec::len), Some(0), "{list}: {again}");
    }
    assert_eq!(fingerprint().await, before);
}

/// Accounts, passwords and roles are the owner's: an update does not touch them, and a deleted role stays deleted.
#[laravel::test(app = configured)]
async fn an_update_leaves_accounts_and_deleted_roles_alone(app: Application) {
    install(&app).await;
    db::query!("DELETE FROM gp247_admin_role WHERE slug = 'manager_content'")
        .update()
        .await
        .expect("owner deletes");
    let before = fingerprint().await;
    assert_eq!(run(&app, &["gp247:update"]).await["ok"], true);
    let after = fingerprint().await;
    for table in [
        "gp247_admin_user",
        "gp247_admin_role",
        "gp247_admin_role_user",
        "gp247_admin_store",
    ] {
        assert_eq!(after[table], before[table], "{table}");
    }
    assert_eq!(rows("gp247_admin_role").await, 2);
}

/// A migration the database has not seen is run by the update.
#[laravel::test(app = configured)]
async fn an_update_runs_the_migrations_of_the_new_version(app: Application) {
    install(&app).await;
    // An older site: the last core table and its migration do not exist yet.
    db::query!("DROP TABLE gp247_admin_extension_service")
        .statement()
        .await
        .expect("drop");
    db::query!("DELETE FROM migrations WHERE migration LIKE '%gp247_admin_extension_service%'")
        .update()
        .await
        .expect("forget");
    let updated = run(&app, &["gp247:update"]).await;
    let ran = updated["data"]["migrations"].as_array().expect("list");
    assert_eq!(ran.len(), 1, "{updated}");
    assert_eq!(rows("gp247_admin_extension_service").await, 0);
}

/// A migration that fails stops the update and is named; the site keeps its data and the next run can go on.
#[laravel::test(app = configured)]
async fn a_failing_migration_stops_the_update_and_is_named(app: Application) {
    install(&app).await;
    // An older site where something else took the name of a table the new version brings.
    db::query!("DROP TABLE gp247_admin_extension_service")
        .statement()
        .await
        .expect("drop");
    db::query!("CREATE VIEW gp247_admin_extension_service AS SELECT 1 AS key")
        .statement()
        .await
        .expect("view");
    db::query!("DELETE FROM migrations WHERE migration LIKE '%gp247_admin_extension_service%'")
        .update()
        .await
        .expect("forget");
    let before = fingerprint().await;
    let failed = run(&app, &["gp247:update"]).await;
    assert_eq!(failed["error"]["code"], "migration_failed", "{failed}");
    let name = failed["data"]["migration"].as_str().expect("name");
    assert!(name.contains("gp247_admin_extension_service"), "{failed}");
    assert_eq!(failed["data"]["completed"], serde_json::json!([]));
    assert_eq!(fingerprint().await, before);
}

/// Without a site there is nothing to update.
#[laravel::test(app = configured)]
async fn an_update_needs_an_installed_site(app: Application) {
    let before = fingerprint().await;
    assert_eq!(run(&app, &["gp247:update"]).await["error"]["code"], "not_installed");
    assert_eq!(fingerprint().await, before);
}

/// Queue workers get the same signal as `queue:restart` sends, so they reload the new version.
#[laravel::test(app = configured)]
async fn an_update_tells_the_queue_workers_to_restart(app: Application) {
    install(&app).await;
    laravel::cache::forget(QUEUE_RESTART_KEY).await.expect("forget");
    assert_eq!(run(&app, &["gp247:update"]).await["ok"], true);
    let ours = laravel::cache::get::<String>(QUEUE_RESTART_KEY).await.expect("cache");
    assert!(ours.is_some());
    app.command_args(["queue:restart"]).await.assert_successful();
    let framework = laravel::cache::get::<String>(QUEUE_RESTART_KEY).await.expect("cache");
    assert!(
        framework.is_some() && framework != ours,
        "the framework writes another key now"
    );
}

/// A backup that cannot be made.
async fn failing_backup(_: Event<SiteUpdating>) -> laravel::Result<()> {
    Err(laravel::Error::from(std::io::Error::other("backup disk full")))
}

/// The core with [`failing_backup`].
fn with_a_failing_backup() -> Application {
    server()
        .with_events(|events, _| {
            events.listen(failing_backup);
        })
        .create()
}

/// What must happen before an update (a backup) can stop it: then nothing changed.
#[laravel::test(app = with_a_failing_backup)]
async fn a_failed_backup_stops_the_update(app: Application) {
    install(&app).await;
    let before = fingerprint().await;
    let stopped = run(&app, &["gp247:update"]).await;
    assert_eq!(stopped["error"]["code"], "before_change_failed", "{stopped}");
    assert_eq!(fingerprint().await, before);
}
