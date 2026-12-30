//! Feature-Test: the owner opens and closes the API on its screen and lets applications in; a key is shown once and never again.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-admin-switch
// @aidlc-story US-CMP-api-connection-key-hashing
// @aidlc-story US-CMP-api-docs-link-from-admin
// @aidlc-adr ADR-compat-foundation-api-route-seam

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::compat_foundation::application::api::connections::{admits, list};
use gp247_core::compat_foundation::application::api::switches::{ApiState, CORE, insert_missing, turn};
use gp247_core::testing::assert_crate_page;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const SCREEN: &str = "/gp247_admin/api_connection";

/// An administrator who may open every screen.
async fn owner() -> AdminUser {
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;
    admin
}

/// Posts `fields` to `path` below the screen.
async fn post(app: &Application, admin: &AdminUser, path: &str, fields: &[(&str, &str)]) -> TestResponse {
    app.post(format!("{SCREEN}{path}"))
        .from(SCREEN)
        .acting_as(admin)
        .form(fields)
        .await
}

/// Whether the administrators' API is on.
async fn core_is_on() -> bool {
    ApiState::read().await.expect("read").is_on(CORE)
}

fn without_api() -> Application {
    support::configure().with_env("GP247_API_MODE", "0").create()
}

/// The screen shows what is open, where it is and the guide in the administrator's language.
#[laravel::test(app = support::create)]
async fn the_owner_sees_what_is_open(app: Application) {
    let admin = owner().await;
    let page = app.get(SCREEN).acting_as(&admin).await;
    let page = page.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::api/Connections", env!("CARGO_MANIFEST_DIR"));
    page.equals("server_on", true)
        .equals("switches.0.name", "api_enabled")
        .equals("switches.0.on", true)
        .equals("switches.1.name", "api_v2_core")
        .equals("switches.1.on", false)
        .equals("switches.1.prefix", "/api/v2/core")
        .equals("guide", "https://gp247.net/en/docs/api/about-api-gp247.html");
}

/// A turned switch is saved; an unknown one, or one without a value, changes nothing.
#[laravel::test(app = support::create)]
async fn a_switch_is_saved_as_soon_as_it_is_turned(app: Application) {
    let admin = owner().await;
    post(&app, &admin, "/switch", &[("name", CORE), ("on", "true")])
        .await
        .assert_redirect();
    assert!(core_is_on().await);
    post(&app, &admin, "/switch", &[("name", CORE)])
        .await
        .assert_redirect_back_with_errors(&["on"]);
    assert!(core_is_on().await);
    post(&app, &admin, "/switch", &[("name", "api_other"), ("on", "true")])
        .await
        .assert_not_found();
    post(&app, &admin, "/switch", &[("name", CORE), ("on", "false")])
        .await
        .assert_redirect();
    assert!(!core_is_on().await);
}

/// Seeing is not changing.
#[laravel::test(app = support::create)]
async fn somebody_who_may_only_look_changes_nothing(app: Application) {
    let viewer = support::staff("viewer").await;
    support::grant_role(&viewer, "view.all").await;
    app.get(SCREEN).acting_as(&viewer).await.assert_ok();
    post(&app, &viewer, "/switch", &[("name", CORE), ("on", "true")])
        .await
        .assert_forbidden();
    assert!(!core_is_on().await);
}

/// What the server has off stays off, whatever is posted.
#[laravel::test(app = without_api)]
async fn a_switch_the_server_locked_cannot_be_turned(app: Application) {
    let admin = owner().await;
    let page = app.get(SCREEN).acting_as(&admin).await;
    page.assert_ok().assert_inertia().equals("server_on", false);
    post(&app, &admin, "/switch", &[("name", CORE), ("on", "true")])
        .await
        .assert_status(409);
    assert!(!core_is_on().await);
}

/// Posts `fields` like [`post`] and returns the key the next page shows, if any.
async fn shown_key(app: &Application, admin: &AdminUser, path: &str, fields: &[(&str, &str)]) -> Option<String> {
    let page = app
        .post(format!("{SCREEN}{path}"))
        .from(SCREEN)
        .acting_as(admin)
        .form(fields)
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia();
    page.page().flash.get("api_key")?.as_str().map(str::to_owned)
}

/// A key is made when none is typed, shown on the next page and gone from the one after.
#[laravel::test(app = support::create)]
async fn a_new_key_is_shown_once(app: Application) {
    let admin = owner().await;
    let erp = [("description", "ERP"), ("name", "erp"), ("active", "true")];
    let key = shown_key(&app, &admin, "", &erp).await.expect("shown");
    assert!(admits("erp", &key).await.expect("check"));
    let page = app.get(SCREEN).acting_as(&admin).await;
    assert!(!page.text().contains(&key));
    let logged = db::query!("SELECT string_agg(input, ' ') FROM gp247_admin_log")
        .scalar::<String>()
        .await;
    assert!(!logged.expect("read").unwrap_or_default().contains(&key));
}

/// Changing a connection keeps its key; asking for a new one ends the old one.
#[laravel::test(app = support::create)]
async fn a_key_stays_until_another_one_is_asked_for(app: Application) {
    let admin = owner().await;
    let chosen = "k".repeat(32);
    let first = [
        ("description", "ERP"),
        ("name", "erp"),
        ("apikey", chosen.as_str()),
        ("active", "true"),
    ];
    assert_eq!(
        shown_key(&app, &admin, "", &first).await,
        None,
        "a key somebody typed needs no showing"
    );
    let id = format!("/{}", list().await.expect("list")[0].id);
    let renamed = [
        ("description", "Stock"),
        ("name", "stock"),
        ("active", "true"),
        ("expire", "2099-01-01"),
    ];
    post(&app, &admin, &id, &renamed).await.assert_redirect();
    assert!(admits("stock", &chosen).await.expect("check"));
    let again = [
        ("description", "Stock"),
        ("name", "stock"),
        ("active", "true"),
        ("make_key", "true"),
    ];
    let new = shown_key(&app, &admin, &id, &again).await.expect("shown");
    assert!(!admits("stock", &chosen).await.expect("check") && admits("stock", &new).await.expect("check"));
    let off = [("description", "Stock"), ("name", "stock")];
    post(&app, &admin, &id, &off).await.assert_redirect();
    assert!(!admits("stock", &new).await.expect("check"), "switched off");
}

/// Names are unique and typed without doubt; a short key is refused; the typed key is masked in the log.
#[laravel::test(app = support::create)]
async fn a_bad_connection_is_refused(app: Application) {
    let admin = owner().await;
    let with = |name: &'static str, key: &'static str| [("description", "x"), ("name", name), ("apikey", key)];
    post(&app, &admin, "", &with("ERP 1", ""))
        .await
        .assert_redirect_back_with_errors(&["name"]);
    post(&app, &admin, "", &with("erp", "short-key"))
        .await
        .assert_redirect_back_with_errors(&["apikey"]);
    post(&app, &admin, "", &with("erp", "")).await.assert_redirect();
    post(&app, &admin, "", &with("erp", ""))
        .await
        .assert_redirect_back_with_errors(&["name"]);
    post(&app, &admin, "/999999", &with("other", ""))
        .await
        .assert_not_found();
    let logged = db::query!("SELECT string_agg(input, ' ') FROM gp247_admin_log")
        .scalar::<String>()
        .await;
    let logged = logged.expect("read").expect("rows");
    assert!(!logged.contains("short-key"), "{logged}");
}

/// A removed connection opens nothing.
#[laravel::test(app = support::create)]
async fn a_removed_connection_opens_nothing(app: Application) {
    let admin = owner().await;
    let key = "k".repeat(40);
    let fields = [
        ("description", "x"),
        ("name", "erp"),
        ("apikey", key.as_str()),
        ("active", "true"),
    ];
    post(&app, &admin, "", &fields).await.assert_redirect();
    let path = format!("/{}/delete", list().await.expect("list")[0].id);
    post(&app, &admin, &path, &[]).await.assert_redirect();
    assert!(!admits("erp", &key).await.expect("check"));
    post(&app, &admin, &path, &[]).await.assert_not_found();
}

/// An update writes the switches a site lacks and keeps what the owner chose.
#[laravel::test(app = support::create)]
async fn an_update_keeps_the_choices_of_the_owner(_app: Application) {
    turn(CORE, true).await.expect("switch");
    assert_eq!(insert_missing().await.expect("insert"), 3);
    assert_eq!(insert_missing().await.expect("insert"), 0);
    assert!(core_is_on().await);
}

/// A form refused for its name comes back without the key typed into it, which would wait in the session.
#[laravel::test(app = support::create)]
async fn a_refused_form_does_not_keep_the_key(app: Application) {
    let admin = owner().await;
    let key = "k".repeat(32);
    let fields = [("description", "ERP"), ("name", "NOT A NAME"), ("apikey", key.as_str())];
    let refused = post(&app, &admin, "", &fields).await;
    refused
        .assert_redirect_back_with_errors(&["name"])
        .assert_session_has_input("description", "ERP")
        .assert_session_missing_input("apikey");
}
