//! Feature-Test: the admin shell gives every admin page its sidebar, store and branded errors, and another crate
//! plugs a menu entry, a screen and a header widget into it through the slot registry without touching the core.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-inertia-react-shell
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-story US-AUI-001
// @aidlc-story US-AUI-006
// @aidlc-story US-admin-shell-store-scoped-resource
// @aidlc-story US-admin-shell-store-scope-ui-root-only
// @aidlc-adr ADR-admin-shell-ui-slot-registry
// @aidlc-adr ADR-admin-shell-shared-props-contract

mod support;

use gp247_core::admin_shell::domain::admin_path::AdminPath;
use gp247_core::admin_shell::domain::registry::{MenuItem, Widget};
use gp247_core::admin_shell::{AdminRegistry, AdminStore, AdminUser, admin_slots, mount_admin};
use gp247_core::compat_foundation::infrastructure::routes::mount_web;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const DASHBOARD: &str = "/gp247_admin";

/// A crate other than the core: a reports screen with its menu entry and header widget, plus a screen it
/// forgot to declare and a guest page it forgot to make public.
struct ReportsProvider;

impl ServiceProvider for ReportsProvider {
    /// Declares the reports screen and its slots.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config)
            .routes(["reports"])
            .menu(
                MenuItem::link("reports", "admin.reports", "reports")
                    .icon("chart")
                    .order(10),
            )
            .header_widget(Widget::new("reports.clock", "reports::Clock", "reports"));
    }

    /// Mounts the screens through the admin shell.
    fn register(&self, app: &mut Registrar) {
        mount_admin(
            app,
            true,
            |route| {
                route.get("/reports/welcome", reports);
            },
            |route| {
                route.get("/reports", reports);
                route.get("/undeclared", reports);
            },
        );
    }
}

/// The reports screen: answers with the store the shell bound to the request.
async fn reports(store: AdminStore) -> String {
    format!("reports of store {}", store.store())
}

/// A crate reusing the core's menu key.
struct ClashingProvider;

impl ServiceProvider for ClashingProvider {
    /// Declares a second `dashboard` entry.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config).menu(MenuItem::link("dashboard", "admin.dashboard", ""));
    }
}

/// Test application with the reports crate installed.
fn with_reports() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(ReportsProvider);
        })
        .create()
}

/// Creates an administrator (rolled back with the test).
async fn administrator() -> AdminUser {
    support::seed_translations().await;
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    support::grant_role(&admin, "administrator").await;
    admin
}

/// An admin page carries the sidebar the administrator may open, the root store and no secrets; on a single-store
/// site the store picker stays hidden (`scopeActive` false).
#[laravel::test(app = support::create)]
async fn an_admin_page_carries_the_sidebar_and_the_root_store(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let page = app.get(DASHBOARD).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::Dashboard", env!("CARGO_MANIFEST_DIR"));
    page.equals(
        "menu",
        json!([
            {"key": "dashboard", "label": "admin.dashboard", "icon": "home", "path": "", "children": []},
            {"key": "extension", "label": "plugin.manager.title", "icon": "puzzle", "path": null, "children": [
                {"key": "extension.list", "label": "plugin.manager.title", "icon": "package", "path": "extension", "children": []},
                {"key": "extension.online", "label": "admin.extension.online", "icon": "store", "path": "extension/online", "children": []},
                {"key": "extension.keys", "label": "plugin.manager.keys", "icon": "key", "path": "extension/keys", "children": []},
            ]},
            {"key": "user_permission", "label": "admin.menu_titles.user_permission", "icon": "users", "path": null, "children": [
                {"key": "user_permission.users", "label": "admin.menu_titles.users", "icon": "user", "path": "user", "children": []},
                {"key": "user_permission.roles", "label": "admin.menu_titles.roles", "icon": "badge", "path": "role", "children": []},
                {"key": "user_permission.permissions", "label": "admin.menu_titles.permission", "icon": "key", "path": "permission", "children": []},
            ]},
            {"key": "system", "label": "admin.menu_titles.ADMIN_SYSTEM", "icon": "settings", "path": null, "children": [
                {"key": "system.store_info", "label": "admin.menu_titles.store_info", "icon": "store", "path": "store_info",
                 "children": []},
                {"key": "system.config", "label": "admin.cfg_title", "icon": "sliders", "path": "config",
                 "children": []},
                {"key": "system.custom_field", "label": "admin.menu_titles.custom_field", "icon": "list", "path": "custom_field", "children": []},
                {"key": "system.media", "label": "admin.file_manager", "icon": "image", "path": "uploads", "children": []},
                {"key": "security.system_alerts", "label": "admin.menu_titles.system_alerts", "icon": "shield",
                 "path": "system_alerts", "children": []},
                {"key": "security.password_policy", "label": "admin.menu_titles.password_policy", "icon": "shield",
                 "path": "password_policy", "children": []},
                {"key": "security.log", "label": "admin.menu_titles.operation_log", "icon": "list", "path": "log", "children": []},
                {"key": "security.login_failures", "label": "admin.menu_titles.login_failures", "icon": "shield",
                 "path": "login_failures", "children": []},
                {"key": "security.security_headers", "label": "admin.menu_titles.security_headers", "icon": "shield",
                 "path": "security_headers", "children": []},
                {"key": "system.api", "label": "admin.menu_titles.api_manager", "icon": "link",
                 "path": "api_connection", "children": []},
                {"key": "system.cache", "label": "admin.menu_titles.cache_manager", "icon": "server",
                 "path": "cache_config", "children": []},
                {"key": "system.server_info", "label": "admin.menu_titles.server_info", "icon": "server",
                 "path": "server_info", "children": []}
            ]}
        ]),
    )
    .equals(
        "headerWidgets",
        json!([
            {"key": "core.alerts", "component": "core::AlertCount"},
            {"key": "core.notices", "component": "core::NoticeBell"}
        ]),
    )
    .equals("store", json!({"id": "1", "isRoot": true, "scopeActive": false}))
    .equals("app.adminPrefix", "/gp247_admin")
    .missing("auth.user.password")
    .missing("auth.user.remember_token");
}

/// A guest sees no sidebar on the sign-in page, and not the exact release the site runs.
#[laravel::test(app = support::create)]
async fn a_guest_sees_no_sidebar(app: Application) {
    app.get("/gp247_admin/auth/login")
        .await
        .assert_inertia()
        .equals("menu", json!([]))
        .equals("headerWidgets", json!([]))
        .equals("app.version", json!(null));
}

/// Test application whose core admin routes are switched off.
fn without_core_routes() -> Application {
    support::configure().with_env("GP247_CORE_ROUTES", "false").create()
}

/// With the core's routes off its screens are neither declared nor listed in the menu.
#[laravel::test(app = without_core_routes)]
async fn switching_the_core_routes_off_removes_their_paths_and_menu(app: Application) {
    app.boot().await.expect("boot");
    let registry = laravel::resolve::<AdminRegistry>().await.expect("registry");
    assert!(registry.menu().is_empty(), "{:?}", registry.menu());
    assert!(!registry.declares(&AdminPath::parse("server_info").unwrap()));
    assert!(!registry.is_public(&AdminPath::parse("auth/login").unwrap()));
    assert!(registry.password_audience("admin").is_some());
}

/// Another crate adds a menu entry, a screen and a header widget, and its screen works on the admin's store.
#[laravel::test(app = with_reports)]
async fn another_crate_plugs_a_menu_entry_a_screen_and_a_header_widget_into_the_shell(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.get(DASHBOARD)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("menu.1.key", "reports")
        .equals("menu.1.path", "reports")
        .equals(
            "headerWidgets",
            json!([
                {"key": "core.alerts", "component": "core::AlertCount"},
                {"key": "reports.clock", "component": "reports::Clock"},
                {"key": "core.notices", "component": "core::NoticeBell"}
            ]),
        );
    app.get("/gp247_admin/reports")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("reports of store 1");
}

/// A screen nobody declared is refused even to a signed-in administrator; guests are sent to sign in first.
#[laravel::test(app = with_reports)]
async fn an_undeclared_admin_screen_is_refused(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.get("/gp247_admin/undeclared")
        .acting_as(&admin)
        .await
        .assert_forbidden();
    app.get("/gp247_admin/undeclared")
        .await
        .assert_redirect_to("/gp247_admin/auth/login");
    app.get("/gp247_admin/reports")
        .await
        .assert_redirect_to("/gp247_admin/auth/login");
}

/// A guest page that was not declared public is refused.
#[laravel::test(app = with_reports)]
async fn a_guest_page_not_declared_public_is_refused(app: Application) {
    app.get("/gp247_admin/reports/welcome").await.assert_forbidden();
}

/// Test application with a crate reusing the core's menu key.
fn with_clash() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(ClashingProvider);
        })
        .create()
}

/// Two crates claiming the same menu key stop the application from starting.
#[laravel::test(app = with_clash)]
#[should_panic(expected = "admin slots are invalid: Menu key `dashboard` is registered twice")]
async fn two_crates_claiming_the_same_menu_key_stop_the_application(app: Application) {
    app.boot().await.expect("boot");
}

/// A crate listing its admin screen as public too.
struct OverlapProvider;

impl ServiceProvider for OverlapProvider {
    /// Declares `overlap` both as an admin screen and as a public page.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config).routes(["overlap"]).public_routes(["overlap"]);
    }

    /// Mounts the screen on the guest side.
    fn register(&self, app: &mut Registrar) {
        mount_admin(
            app,
            true,
            |route| {
                route.get("/overlap", reports);
            },
            |_| {},
        );
    }
}

/// Test application with a screen declared both admin and public.
fn with_overlap() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(OverlapProvider);
        })
        .create()
}

/// Listing an admin screen as public as well does not open it to guests.
#[laravel::test(app = with_overlap)]
async fn an_admin_screen_also_listed_as_public_stays_closed_to_guests(app: Application) {
    app.get("/gp247_admin/overlap").await.assert_forbidden();
}

/// A crate mounting plain web routes inside the admin area.
struct SneakyProvider;

impl ServiceProvider for SneakyProvider {
    /// Mounts a screen under the admin prefix without the admin shell.
    fn register(&self, app: &mut Registrar) {
        mount_web(app, "gp247_admin/reports", true, |route| {
            route.get("/", reports);
        });
    }
}

/// Test application with a crate mounting unguarded routes in the admin area.
fn with_sneaky_routes() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(SneakyProvider);
        })
        .create()
}

/// Routes mounted inside the admin area without the admin shell stop the application from starting.
#[laravel::test(app = with_sneaky_routes)]
#[should_panic(
    expected = "routes under the admin prefix `/gp247_admin` must be mounted with `admin_shell::mount_admin`"
)]
async fn plain_routes_inside_the_admin_area_stop_the_application(app: Application) {
    app.boot().await.expect("boot");
}

/// Test application whose admin area would sit at the site root.
fn with_root_admin() -> Application {
    support::configure().with_env("GP247_ADMIN_PREFIX", "/").create()
}

/// An admin area at the site root stops the application from starting.
#[laravel::test(app = with_root_admin)]
#[should_panic(expected = "GP247_ADMIN_PREFIX must not be empty")]
async fn an_admin_area_at_the_site_root_stops_the_application(app: Application) {
    app.boot().await.expect("boot");
}

/// An admin screen that finds nothing shows the branded, translated error page with the shell's props.
#[laravel::test(app = support::create)]
async fn a_screen_that_finds_nothing_shows_the_branded_error_page(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let page = app
        .post("/gp247_admin/password_policy/robots")
        .acting_as(&admin)
        .await
        .assert_not_found()
        .assert_inertia();
    assert_crate_page(&page, "core::Error", env!("CARGO_MANIFEST_DIR"));
    page.equals("error.status", 404)
        .has("i18n.url")
        .equals("app.adminPrefix", "/gp247_admin");
}

/// A refused admin screen shows the refusal page inside the shell, with the sidebar the administrator may use.
#[laravel::test(app = with_reports)]
async fn a_refused_admin_screen_shows_the_refusal_page_inside_the_shell(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let page = app
        .get("/gp247_admin/undeclared")
        .acting_as(&admin)
        .await
        .assert_forbidden()
        .assert_inertia();
    assert_crate_page(&page, "core::Deny", env!("CARGO_MANIFEST_DIR"));
    page.equals("path", "/gp247_admin/undeclared")
        .equals("method", "GET")
        .equals("menu.0.key", "dashboard");
}

/// Every admin route of the core is declared to the registry, as a screen or as a public page.
#[laravel::test(app = support::create)]
async fn every_core_admin_route_is_declared_to_the_registry(app: Application) {
    let listing = app.command("route:list --json --path=gp247_admin").await;
    listing.assert_successful();
    let routes: Vec<serde_json::Value> = serde_json::from_str(listing.output()).expect("route list JSON");
    let registry = laravel::resolve::<AdminRegistry>().await.unwrap();
    assert!(routes.len() >= 12, "{routes:?}");
    for route in &routes {
        let uri = route["uri"].as_str().expect("uri");
        let relative = uri.trim_start_matches('/').trim_start_matches("gp247_admin");
        let path = AdminPath::parse(relative).unwrap_or_else(|error| panic!("{uri}: {error}"));
        assert!(
            registry.declares(&path) || registry.is_public(&path),
            "{uri} is not declared"
        );
    }
}
