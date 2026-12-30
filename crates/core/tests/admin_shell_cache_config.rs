//! Feature-Test: the owner sees where the cache lives and has parts of it read again, without anybody being signed out
//! or a blocked client being let in.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-performance-cache-screen
// @aidlc-story US-AUI-cache-config-hardening
// @aidlc-story US-DEP-005
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

mod support;

use gp247_core::admin_shell::application::cache_actions::{CacheAction, cache_action};
use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_crate_page;
use laravel::config::{Config, Env};
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::rate_limit::{self, Limit};
use laravel::testing::prelude::*;
use serde_json::json;
use support::operations::{administrator, only_row, rows};

const PASSWORD: &str = "Correct-Horse-9";
const SCREEN: &str = "/gp247_admin/cache_config";
const RUN: &str = "/gp247_admin/cache_config/run";

/// A crate whose button fails.
struct FaultyProvider;

impl ServiceProvider for FaultyProvider {
    /// Registers the button.
    fn config(&self, config: &mut Config, _env: &Env) {
        cache_action(
            config,
            CacheAction {
                key: "faulty",
                label: "Faulty",
                hint: "Fails",
                order: 1,
                run: || Box::pin(async { Err(laravel::Error::msg("secret-of-the-cache")) }),
            },
        );
    }
}

/// Test application with the faulty button.
fn with_faulty() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(FaultyProvider);
        })
        .create()
}

/// The setting `greeting` as the running site reads it.
async fn greeting() -> Option<String> {
    let repository = laravel::resolve::<CoreConfigRepository>().await.unwrap();
    repository.get(&StoreId::global(), "greeting").await.unwrap()
}

/// Whoever signed in stays signed in after every button.
#[laravel::test(app = support::create)]
async fn no_button_signs_anybody_out(app: Application) {
    administrator("owner").await;
    let login = "/gp247_admin/auth/login";
    let signed_in = app
        .post(login)
        .from(login)
        .form([("username", "owner"), ("password", PASSWORD)])
        .await;
    signed_in.assert_redirect();
    let page = app
        .get(SCREEN)
        .with_cookies_from(&signed_in)
        .await
        .assert_ok()
        .assert_inertia();
    let actions = page
        .prop("actions")
        .and_then(|a| a.as_array())
        .cloned()
        .expect("actions");
    for action in actions {
        app.post(RUN)
            .from(SCREEN)
            .with_cookies_from(&signed_in)
            .json(json!({ "action": action["key"] }))
            .await
            .assert_redirect_to(SCREEN);
    }
    app.get(SCREEN).with_cookies_from(&signed_in).await.assert_ok();
}

/// A setting changed in the database by hand is read after the button; limits stay.
#[laravel::test(app = support::create)]
async fn refreshing_shows_what_changed_and_keeps_limits(app: Application) {
    let admin = administrator("owner").await;
    app.freeze_time();
    let store = StoreId::global().to_string();
    db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort)
           VALUES ('', 'x', 'greeting', 'old', 0, {store}, 0)"#
    )
    .insert()
    .await
    .unwrap();
    laravel::resolve::<CoreConfigRepository>()
        .await
        .unwrap()
        .invalidate(&StoreId::global())
        .await
        .unwrap();
    assert_eq!(greeting().await.as_deref(), Some("old"));
    db::query!("UPDATE gp247_admin_config SET value = 'new' WHERE key = 'greeting'")
        .update()
        .await
        .unwrap();
    assert_eq!(greeting().await.as_deref(), Some("old"), "still the kept value");
    let blocked = async || {
        rate_limit::attempt("test:blocked", Limit::per_minute(1))
            .await
            .unwrap()
            .is_err()
    };
    assert!(!blocked().await);

    let pressed = app
        .post(RUN)
        .from(SCREEN)
        .acting_as(&admin)
        .json(json!({ "action": "runtime" }))
        .await;
    pressed.assert_redirect_to(SCREEN);

    assert_eq!(greeting().await.as_deref(), Some("new"));
    assert!(blocked().await, "a counter was lost");
    assert_eq!(only_row().await.content()["data"]["action"], "runtime");
}

/// The screen names the driver, the state of the cache and the buttons, translated.
#[laravel::test(app = support::create)]
async fn the_screen_tells_the_state_and_offers_the_buttons(app: Application) {
    let admin = administrator("owner").await;
    let page = app.get(SCREEN).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::system/CacheConfig", env!("CARGO_MANIFEST_DIR"));
    page.equals("driver", "memory")
        .equals("statuses.1.key", "cache_store")
        .equals("statuses.1.level", "critical")
        .equals(
            "statuses.1.message",
            "The cache keeps nothing between requests — sign-in limits, locks and confirmation codes stop working.",
        )
        .has("statuses.1.detail")
        .equals("actions.0.key", "runtime")
        .equals("actions.0.label", "Settings, texts and permissions");
}

/// Somebody who may only look presses nothing.
#[laravel::test(app = support::create)]
async fn somebody_who_may_only_look_presses_no_button(app: Application) {
    administrator("owner").await;
    let auditor = support::staff("auditor").await;
    support::grant_role(&auditor, "view.all").await;
    let page = app.get(SCREEN).acting_as(&auditor).await.assert_ok().assert_inertia();
    page.equals("statuses.1.detail", serde_json::Value::Null);
    app.post(RUN)
        .acting_as(&auditor)
        .json(json!({ "action": "runtime" }))
        .await
        .assert_forbidden();
    assert_eq!(rows().await[0].result(), "denied");
}

/// An unknown button and one that fails are refused with a general message.
#[laravel::test(app = with_faulty)]
async fn a_button_that_fails_says_so_without_the_reason(app: Application) {
    let admin = administrator("owner").await;
    for action in ["faulty", "missing"] {
        let response = app
            .post(RUN)
            .from(SCREEN)
            .acting_as(&admin)
            .header("accept", "application/json")
            .json(json!({ "action": action }))
            .await;
        response.assert_status(422);
        assert!(!response.text().contains("secret-of-the-cache"), "{action}");
    }
}
