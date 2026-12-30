//! Feature-Test: the owner installs a site on an empty database with one command.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-fresh-install-upgrade-baseline
// @aidlc-adr ADR-installer-deploy-install-state-and-idempotency
// @aidlc-adr ADR-installer-deploy-install-step-registry

mod support;

use std::sync::Arc;

use gp247_core::admin_shell::AdminUser;
use gp247_core::admin_shell::infrastructure::commands::{NewAdministrator, create_administrator};
use gp247_core::installer_deploy::infrastructure::commands::{
    ADMIN_PASSWORD_AGAIN_PROMPT, ADMIN_PASSWORD_PROMPT, EMAIL_QUESTION, INSTALL_QUESTION,
};
use gp247_core::installer_deploy::{InstallContext, InstallStep, StepFuture, StepKind, install_steps};
use laravel::config::{Config, Env};
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::hash::Password;
use laravel::testing::prelude::*;
use support::install::{EMAIL, configured, empty_database, fingerprint, install, rows, run, server, text};

/// A made up password the default policy accepts.
const CHOSEN: &str = "Quiet-Harbour-2048!";

/// A crate whose data step always fails, after every other step.
struct BrokenStep;

impl InstallStep for BrokenStep {
    fn name(&self) -> &'static str {
        "test.broken"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async {
            Err(laravel::Error::from(std::io::Error::other(
                "disk of secret-host is full",
            )))
        })
    }
}

/// Provider of [`BrokenStep`].
struct BrokenProvider;

impl ServiceProvider for BrokenProvider {
    fn config(&self, config: &mut Config, _: &Env) {
        install_steps(config).add(Arc::new(BrokenStep));
    }
}

/// The core plus a crate whose step fails.
fn with_a_broken_crate() -> Application {
    server()
        .with_providers(|providers| {
            providers.add(BrokenProvider);
        })
        .create()
}

/// On an empty database one command creates the tables, the store and an administrator who can sign in with the
/// password shown, and leaves no migration for the first update.
#[laravel::test(app = configured)]
async fn installing_on_an_empty_database_gives_a_working_site(app: Application) {
    empty_database().await;
    let envelope = install(&app).await;
    assert!(
        envelope["data"]["migrations"]
            .as_array()
            .is_some_and(|names| !names.is_empty())
    );
    assert_eq!(
        text("gp247_admin_store", "code", "id", "1").await.as_deref(),
        Some("gp247_shop")
    );
    assert_eq!(rows("gp247_admin_store_description").await, 3);
    assert_eq!(rows("gp247_admin_language").await, 3);

    let admin = &envelope["data"]["admin"];
    assert_eq!(
        (admin["username"].as_str(), admin["email"].as_str()),
        (Some("admin"), Some(EMAIL))
    );
    let password = admin["password"].as_str().expect("generated password").to_string();
    assert!(password.chars().count() >= 12);
    let user = AdminUser::query().first_or_fail().await.expect("administrator");
    assert!(user.is_active());
    assert!(laravel::hash::check(&password, user.password.as_str()).await);
    assert_eq!(rows("gp247_admin_role_user").await, 1);

    let info = run(&app, &["gp247:info"]).await;
    assert_eq!(info["data"]["installed"], true);
    assert_eq!(info["data"]["pending_migrations"], 0);
}

/// A database that was only migrated is finished by the same command.
#[laravel::test(app = configured)]
async fn installing_finishes_a_database_that_was_only_migrated(app: Application) {
    assert_eq!(run(&app, &["gp247:info"]).await["data"]["installed"], false);
    let envelope = install(&app).await;
    assert_eq!(envelope["data"]["migrations"].as_array().map(Vec::len), Some(0));
    assert_eq!(run(&app, &["gp247:info"]).await["data"]["installed"], true);
}

/// An account made beforehand without the administrator role can manage nothing: the owner is told, and how to repair it.
#[laravel::test(app = configured)]
async fn a_site_nobody_can_manage_is_pointed_out(app: Application) {
    create_administrator(&NewAdministrator {
        username: "clerk".into(),
        email: "clerk@example.test".into(),
        name: None,
        password: Password::from("a made up password".to_string()),
    })
    .await
    .expect("insert")
    .expect("account");
    let envelope = install(&app).await;
    assert!(envelope["data"]["admin"].is_null());
    assert!(
        envelope["warnings"].to_string().contains("gp247:admin-role"),
        "{envelope}"
    );
}

/// Without `--force` a script is refused, and a person who answers no changes nothing.
#[laravel::test(app = configured)]
async fn nothing_happens_until_the_owner_agrees(app: Application) {
    let before = fingerprint().await;
    let refused = run(&app, &["gp247:install", "--admin-email", EMAIL]).await;
    assert_eq!(refused["error"]["code"], "confirmation_required");
    app.command_args(["gp247:install"])
        .expects_question(EMAIL_QUESTION, EMAIL)
        .expects_confirmation(INSTALL_QUESTION, false)
        .await
        .assert_successful();
    assert_eq!(fingerprint().await, before);
}

/// The owner who answers yes sees the password once.
#[laravel::test(app = configured)]
async fn the_owner_sees_the_generated_password_once(app: Application) {
    let result = app
        .command_args(["gp247:install"])
        .expects_question(EMAIL_QUESTION, EMAIL)
        .expects_confirmation(INSTALL_QUESTION, true)
        .await;
    result.assert_successful();
    assert_eq!(result.output().matches("Password: ").count(), 1, "{}", result.output());
}

/// The owner may choose the password: a weak or mistyped one is refused before anything is written, a good one signs in and
/// is never printed.
#[laravel::test(app = configured)]
async fn the_owner_can_choose_the_password(app: Application) {
    let before = fingerprint().await;
    let typed = |first: &'static str, again: &'static str| {
        app.command_args(["gp247:install", "--admin-email", EMAIL, "--admin-password-stdin"])
            .expects_password(ADMIN_PASSWORD_PROMPT, first)
            .expects_password(ADMIN_PASSWORD_AGAIN_PROMPT, again)
    };
    typed("short", "short").await.assert_failed();
    typed(CHOSEN, "something else").await.assert_failed();
    assert_eq!(fingerprint().await, before);

    let result = typed(CHOSEN, CHOSEN).expects_confirmation(INSTALL_QUESTION, true).await;
    result.assert_successful();
    assert!(!result.output().contains(CHOSEN) && !result.error_output().contains(CHOSEN));
    app.post("/gp247_admin/auth/login")
        .form([("username", "admin"), ("password", CHOSEN)])
        .await
        .assert_redirect_to("/gp247_admin");
}

/// A missing or wrong email, a short login name: refused together, before anything is written.
#[laravel::test(app = configured)]
async fn a_wrong_account_is_refused_before_anything_is_written(app: Application) {
    empty_database().await;
    let missing = run(&app, &["gp247:install", "--force"]).await;
    assert_eq!(missing["error"]["code"], "invalid_input");
    assert!(missing["data"]["errors"]["admin-email"].is_array(), "{missing}");
    let wrong = run(
        &app,
        &[
            "gp247:install",
            "--force",
            "--admin-username",
            "a",
            "--admin-email",
            "nobody",
        ],
    )
    .await;
    assert!(wrong["data"]["errors"]["admin-username"].is_array() && wrong["data"]["errors"]["admin-email"].is_array());
    assert!(fingerprint().await.is_empty());
}

/// When a step of any crate fails, none of the data stays, the cause is not printed, and the next run can finish.
#[laravel::test(app = with_a_broken_crate)]
async fn a_failing_step_leaves_no_data(app: Application) {
    let before = fingerprint().await;
    let failed = run(&app, &["gp247:install", "--force", "--admin-email", EMAIL]).await;
    assert_eq!(failed["error"]["code"], "step_failed");
    assert_eq!(failed["data"]["step"], "test.broken");
    assert!(!failed.to_string().contains("secret-host"), "{failed}");
    assert_eq!(fingerprint().await, before);
    assert_eq!(run(&app, &["gp247:info"]).await["data"]["installed"], false);
}

/// Tables of another application in the same database are pointed out before the owner agrees.
#[laravel::test(app = configured)]
async fn tables_of_another_application_are_pointed_out(app: Application) {
    db::query!("CREATE TABLE wp_posts (id integer)")
        .statement()
        .await
        .expect("foreign table");
    let result = app
        .command_args(["gp247:install"])
        .expects_question(EMAIL_QUESTION, EMAIL)
        .expects_confirmation(INSTALL_QUESTION, false)
        .await;
    result.assert_error_output_contains("1 table(s) of something else");
}
