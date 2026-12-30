//! Feature-Test: installing again can never damage a site that runs (RISK-OPS-cli-install-destructive-reinstall).
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-adr ADR-installer-deploy-install-state-and-idempotency
// @aidlc-adr ADR-installer-deploy-in-process-migration-lock

mod support;

use laravel::testing::prelude::*;
use support::install::{EMAIL, another_install, configured, fingerprint, install, rows, run};

/// `gp247:install --force` on an installed site is refused and not one row of any table changes.
#[laravel::test(app = configured)]
async fn installing_again_changes_no_row_even_with_force(app: Application) {
    install(&app).await;
    let before = fingerprint().await;
    assert!(before.len() > 20, "{}", before.len());
    for arguments in [
        &["gp247:install", "--force", "--admin-email", EMAIL][..],
        &[
            "gp247:install",
            "--force",
            "--admin-username",
            "other",
            "--admin-email",
            "other@example.test",
        ],
        &["gp247:install"],
    ] {
        let refused = run(&app, arguments).await;
        assert_eq!(refused["error"]["code"], "already_installed", "{refused}");
    }
    assert_eq!(fingerprint().await, before);
}

/// While an install or update runs, another one is turned away without touching anything.
#[laravel::test(app = configured)]
async fn a_second_install_at_the_same_time_is_turned_away(app: Application) {
    let other = another_install().await;
    let busy = run(&app, &["gp247:install", "--force", "--admin-email", EMAIL]).await;
    assert_eq!(busy["error"]["code"], "operation_in_progress");
    assert_eq!(rows("gp247_admin_store").await, 0);
    other.rollback().await.expect("the other process ends");
    install(&app).await;
    let other = another_install().await;
    assert_eq!(
        run(&app, &["gp247:update"]).await["error"]["code"],
        "operation_in_progress"
    );
    other.rollback().await.expect("the other process ends");
    assert_eq!(run(&app, &["gp247:update"]).await["ok"], true);
}

/// A database that already has an administrator keeps it: the missing data is added, no second account.
#[laravel::test(app = configured)]
async fn an_existing_administrator_is_kept(app: Application) {
    support::staff("keeper").await;
    let envelope = run(&app, &["gp247:install", "--force"]).await;
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert!(envelope["data"]["admin"].is_null());
    assert_eq!(rows("gp247_admin_user").await, 1);
}
