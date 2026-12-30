//! Feature-Test (app level): with the settings of the Docker stack, a Redis that does not answer signs nobody out, brings
//! no used password link back and is named by the doctor as something to look at, not as a site that is down.
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-story US-installer-deploy-docker-compose-stack
// @aidlc-story US-AUI-007
// @aidlc-adr ADR-installer-deploy-redis-optional-at-runtime

use gp247_core::admin_shell::AdminUser;
use gp247_core::rbac::application::seed::{assign_role, seed_rbac};
use gp247_core::testing::assert_test_database;
use laravel::auth::ResetPasswordEmail;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

const LOGIN: &str = "/gp247_admin/auth/login";
const FORGOT: &str = "/gp247_admin/auth/forgot";
const RESET: &str = "/gp247_admin/auth/reset";
const DASHBOARD: &str = "/gp247_admin";
const PASSWORD: &str = "Correct-Horse-9";

/// The settings of `deploy/docker/compose.yaml`, with a Redis nobody started.
fn redis_is_down() -> Application {
    app::testing::configure()
        .with_env("CACHE_STORE", "database")
        .with_env("SESSION_DRIVER", "database")
        .with_env("GP247_CONTENT_CACHE", "redis")
        .with_env("REDIS_URL", "redis://127.0.0.1:1")
        .create()
}

/// Creates the administrator `owner`.
async fn administrator() {
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: PASSWORD,
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    seed_rbac("gp247_admin").await.expect("seed default roles");
    assign_role("owner", "administrator")
        .await
        .expect("assign role")
        .expect("known administrator and role");
}

#[laravel::test(app = redis_is_down)]
async fn an_administrator_works_while_redis_is_down(app: Application) {
    assert_test_database().await;
    administrator().await;
    let signed_in = app
        .post(LOGIN)
        .from(LOGIN)
        .form([("username", "owner"), ("password", PASSWORD)])
        .await;
    signed_in.assert_redirect_to(DASHBOARD);
    app.get(DASHBOARD).with_cookies_from(&signed_in).await.assert_ok();
}

/// A link replaced by a newer one no longer sets a password: links are kept where a stopped Redis cannot bring one back.
#[laravel::test(app = redis_is_down)]
async fn a_replaced_password_link_stays_replaced(app: Application) {
    assert_test_database().await;
    let mail = mail::fake();
    administrator().await;
    for _ in 0..2 {
        app.post(FORGOT)
            .from(FORGOT)
            .form([("email", "owner@example.test")])
            .await
            .assert_redirect_to(FORGOT);
        app.travel(2.minutes());
    }
    let tokens: Vec<String> = mail
        .queued::<ResetPasswordEmail>()
        .iter()
        .map(|sent| sent.mailable().token.clone())
        .collect();
    assert_eq!(tokens.len(), 2);
    let use_link = async |token: &str| {
        let password = "Brand new phrase 42";
        app.post(RESET)
            .from(format!("{RESET}/{token}?username=owner").as_str())
            .form([
                ("token", token),
                ("username", "owner"),
                ("password", password),
                ("password_confirmation", password),
            ])
            .await
            .header("location")
            .map(str::to_string)
    };
    assert!(
        !use_link(&tokens[0]).await.expect("redirect").ends_with(LOGIN),
        "the old link"
    );
    assert!(
        use_link(&tokens[1]).await.expect("redirect").ends_with(LOGIN),
        "the new link"
    );
}

/// The line `name` of the envelope of a command.
fn line(envelope: &Value, name: &str) -> Value {
    envelope["data"]["checks"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["name"] == name))
        .cloned()
        .unwrap_or_else(|| panic!("no line {name}: {envelope}"))
}

/// The doctor names the stopped Redis with what to do; installing is not refused because of it.
#[laravel::test(app = redis_is_down)]
async fn the_doctor_names_a_stopped_redis_without_stopping_anything(app: Application) {
    let run = async |arguments: &[&str]| -> Value {
        let result = app.command_args(arguments).await;
        serde_json::from_str(result.output().trim()).unwrap_or_else(|error| panic!("{error}: {}", result.output()))
    };
    let doctor = run(&["gp247:doctor", "--json"]).await;
    let content = line(&doctor, "content_cache");
    assert_eq!(content["status"], "warn", "{content}");
    let detail = content["detail"].as_str().expect("detail");
    assert!(detail.contains("Redis") && detail.contains("slower"), "{detail}");
    assert_eq!(line(&doctor, "cache_connection")["status"], "pass");
    let checked = run(&["gp247:install", "--check", "--json"]).await;
    assert_eq!(line(&checked, "content_cache")["status"], "warn");
}
