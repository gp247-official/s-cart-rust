//! Feature-Test: an update that would lose data stops before it changes anything, says what is lost, and runs once the owner
//! confirms a backup. What an update will do can be asked first.
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-adr ADR-installer-deploy-destructive-migration-gate

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};

use gp247_core::installer_deploy::application::breaking::breaking_migrations;
use gp247_core::installer_deploy::application::update::SiteUpdating;
use gp247_core::schema::limit_lock_wait;
use gp247_core::testing::ConcurrentDatabase;
use laravel::config::{Config, Env};
use laravel::db;
use laravel::event::Event;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use support::install::{fingerprint, install, rows, run, server};

/// The migration the tests declare as one that loses data; a real one, so that running it changes something.
const MIGRATION: &str = "2026_12_08_100004_create_gp247_admin_extension_service_table";
const LOSES: &str = "the addresses of external services";
/// Times something was told that an update begins.
static ANNOUNCED: AtomicUsize = AtomicUsize::new(0);

/// A crate that declares [`MIGRATION`].
struct NewVersion;

impl ServiceProvider for NewVersion {
    fn config(&self, config: &mut Config, _env: &Env) {
        breaking_migrations(config).add(MIGRATION, LOSES);
    }
}

async fn announced(_: Event<SiteUpdating>) -> laravel::Result<()> {
    ANNOUNCED.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

fn new_version() -> Application {
    server()
        .with_providers(|providers| {
            providers.add(NewVersion);
        })
        .with_events(|events, _| {
            events.listen(announced);
        })
        .create()
}

/// Installs the site and takes it back to before [`MIGRATION`].
async fn older_site(app: &Application) {
    install(app).await;
    db::query!("DROP TABLE gp247_admin_extension_service")
        .statement()
        .await
        .expect("drop");
    db::query!("DELETE FROM migrations WHERE migration = {MIGRATION}")
        .update()
        .await
        .expect("forget");
}

#[laravel::test(app = new_version)]
async fn an_update_that_loses_data_waits_for_a_backup(app: Application) {
    older_site(&app).await;
    let before = fingerprint().await;

    let stopped = run(&app, &["gp247:update"]).await;
    assert_eq!(stopped["error"]["code"], "backup_required", "{stopped}");
    let message = stopped["error"]["message"].as_str().expect("message");
    assert!(
        message.contains(LOSES) && message.contains("--backup-confirmed"),
        "{message}"
    );
    assert_eq!(stopped["data"]["breaking"][0]["name"], MIGRATION);
    assert_eq!(fingerprint().await, before, "nothing changed");
    assert_eq!(ANNOUNCED.load(Ordering::SeqCst), 0, "nothing was announced");

    let updated = run(&app, &["gp247:update", "--backup-confirmed"]).await;
    assert_eq!(
        updated["data"]["migrations"],
        serde_json::json!([MIGRATION]),
        "{updated}"
    );
    assert_eq!(rows("gp247_admin_extension_service").await, 0, "the table is there");
    assert_eq!(ANNOUNCED.load(Ordering::SeqCst), 1);
    assert_eq!(
        run(&app, &["gp247:update"]).await["ok"],
        true,
        "nothing is left to confirm"
    );
}

#[laravel::test(app = new_version)]
async fn what_an_update_will_do_can_be_asked_first(app: Application) {
    older_site(&app).await;
    let before = fingerprint().await;
    let blocked = run(&app, &["gp247:update", "--check"]).await;
    assert_eq!(blocked["error"]["code"], "backup_required", "{blocked}");
    assert_eq!(
        (&blocked["data"]["pending_count"], &blocked["data"]["breaking_count"]),
        (&1.into(), &1.into())
    );
    let ready = run(&app, &["gp247:update", "--check", "--backup-confirmed"]).await;
    assert_eq!(
        (&ready["ok"], &ready["data"]["pending_count"]),
        (&true.into(), &1.into()),
        "{ready}"
    );
    let told = app
        .command_args(["gp247:update", "--check", "--backup-confirmed"])
        .await;
    // Messages for people go to the error output, so that a script can read the other one.
    let text = format!("{}{}", told.output(), told.error_output());
    assert!(
        text.contains(MIGRATION) && text.contains("Nothing was changed"),
        "{text}"
    );
    assert_eq!(fingerprint().await, before, "asking changes nothing");
}

/// The core without anything declared: an ordinary update asks nobody.
#[laravel::test(app = support::install::configured)]
async fn an_update_that_only_adds_needs_no_confirmation(app: Application) {
    older_site(&app).await;
    let plan = run(&app, &["gp247:update", "--check"]).await;
    assert_eq!(
        (&plan["ok"], &plan["data"]["breaking_count"]),
        (&true.into(), &0.into()),
        "{plan}"
    );
    assert_eq!(run(&app, &["gp247:update"]).await["ok"], true);
    let plan = run(&app, &["gp247:update", "--check"]).await;
    assert_eq!(plan["data"]["pending_count"], 0);
}

/// Without a site there is nothing to plan, also when its tables are there already: the update itself would refuse.
#[laravel::test(app = support::install::configured)]
async fn a_plan_needs_an_installed_site(app: Application) {
    let plan = async || run(&app, &["gp247:update", "--check"]).await["error"]["code"].clone();
    assert_eq!(plan().await, "not_installed");
    support::install::empty_database().await;
    assert_eq!(plan().await, "not_installed");
}

/// A crate with a typing mistake.
struct Mistyped;

impl ServiceProvider for Mistyped {
    fn config(&self, config: &mut Config, _env: &Env) {
        breaking_migrations(config).add("2027_01_01_000000_no_such_migration", "nothing");
    }
}

/// The core with [`Mistyped`].
fn mistyped() -> Application {
    server()
        .with_providers(|providers| {
            providers.add(Mistyped);
        })
        .create()
}

/// A declaration nobody can match would let the migration run without a backup, so the site does not start.
#[laravel::test(app = mistyped)]
#[should_panic(expected = "2027_01_01_000000_no_such_migration")]
async fn a_mistyped_declaration_stops_the_start(app: Application) {
    app.boot().await.expect("boot");
}

/// A table that stays busy ends the migration after a few seconds instead of holding up the shop.
#[laravel::test(app = support::create_concurrent)]
async fn a_busy_table_does_not_hold_up_the_shop(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    let connection = db::default_connection().expect("connection");
    let mut report = connection.begin().await.expect("a long report");
    db::query!(&mut report, "LOCK TABLE gp247_admin_country IN ACCESS SHARE MODE")
        .statement()
        .await
        .expect("read");
    let started = std::time::Instant::now();
    let changed = async {
        let mut migration = connection.begin().await?;
        limit_lock_wait(&mut migration).await?;
        db::query!(&mut migration, "ALTER TABLE gp247_admin_country ADD COLUMN note text")
            .statement()
            .await
    }
    .await;
    let waited = started.elapsed().as_secs();
    let error = format!("{:#}", changed.expect_err("the table is busy"));
    assert!(error.contains("lock timeout"), "{error}");
    assert!((4..=20).contains(&waited), "waited {waited} s");
    report.rollback().await.expect("end");
}
