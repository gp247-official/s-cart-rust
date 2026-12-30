//! Feature-Test: the sidebar, header widgets, dashboard widgets and configuration tabs show an administrator only
//! the screens their roles and permissions open; hiding is a convenience, the request is still authorized.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-002
// @aidlc-adr ADR-rbac-single-authorization-decision

mod support;

use gp247_core::admin_shell::domain::registry::{MenuItem, Widget};
use gp247_core::admin_shell::{admin_slots, mount_admin};
use gp247_core::testing::assert_test_database;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;

/// A reports crate with a menu entry, a header widget and a dashboard widget.
struct ReportsProvider;

impl ServiceProvider for ReportsProvider {
    /// Declares the reports screen and its slots.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config)
            .routes(["reports"])
            .menu(MenuItem::link("reports", "admin.reports", "reports").order(10))
            .header_widget(Widget::new("reports.clock", "reports::Clock", "reports"))
            .dashboard_widget(Widget::new("reports.sales", "reports::Sales", "reports"));
    }

    /// Mounts the reports screen.
    fn register(&self, app: &mut Registrar) {
        mount_admin(
            app,
            true,
            |_| {},
            |route| {
                route.get("/reports", async || "reports");
            },
        );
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

/// Keys of the sidebar entries, children flattened.
fn menu_keys(page: &laravel::inertia::AssertablePage) -> Vec<String> {
    let mut keys = Vec::new();
    let menu = page.prop("menu").cloned().unwrap_or_default();
    for node in menu.as_array().into_iter().flatten() {
        keys.push(node["key"].as_str().unwrap_or_default().to_string());
        for child in node["children"].as_array().into_iter().flatten() {
            keys.push(child["key"].as_str().unwrap_or_default().to_string());
        }
    }
    keys
}

/// A staff member sees only the entries and widgets of the screens they may open.
#[laravel::test(app = with_reports)]
async fn a_staff_member_sees_only_the_entries_of_screens_they_may_open(app: Application) {
    assert_test_database().await;
    let staff = support::staff("clerk").await;
    support::grant_permission(&staff, "dashboard", "GET::gp247_admin").await;
    support::grant_permission(&staff, "server_info.view", "GET::gp247_admin/server_info").await;

    let page = app
        .get("/gp247_admin")
        .acting_as(&staff)
        .await
        .assert_ok()
        .assert_inertia();

    assert_eq!(
        menu_keys(&page),
        ["dashboard", "system", "system.server_info"],
        "only the granted screens and their group"
    );
    // Everybody has notices of their own, so the bell needs no permission.
    page.equals(
        "headerWidgets",
        serde_json::json!([{"key": "core.notices", "component": "core::NoticeBell"}]),
    )
    .equals("widgets", serde_json::json!([]));
}

/// An administrator sees every entry and widget.
#[laravel::test(app = with_reports)]
async fn an_administrator_sees_every_entry_and_widget(app: Application) {
    assert_test_database().await;
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;

    let page = app
        .get("/gp247_admin")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();

    let keys = menu_keys(&page);
    for key in [
        "dashboard",
        "reports",
        "system.config",
        "security.password_policy",
        "system.server_info",
    ] {
        assert!(keys.iter().any(|k| k == key), "{key} missing from {keys:?}");
    }
    page.equals("headerWidgets.1.key", "reports.clock")
        .equals("widgets.1.key", "reports.sales");
}

/// The sidebar leaves out Configuration for a staff member allowed on the hub but on none of its tabs, since the
/// hub would only refuse them.
#[laravel::test(app = support::create)]
async fn the_sidebar_leaves_out_configuration_when_no_tab_of_it_opens(app: Application) {
    assert_test_database().await;
    let staff = support::staff("hub_reader").await;
    support::grant_permission(
        &staff,
        "config.hub.info",
        "GET::gp247_admin/config,GET::gp247_admin/server_info",
    )
    .await;

    let page = app
        .get("/gp247_admin/server_info")
        .acting_as(&staff)
        .await
        .assert_ok()
        .assert_inertia();

    let keys = menu_keys(&page);
    assert!(keys.iter().any(|k| k == "system.server_info"), "{keys:?}");
    assert!(!keys.iter().any(|k| k == "system.config"), "{keys:?}");
}

/// The configuration hub opens the first tab the staff member may open, skipping the others.
#[laravel::test(app = support::create)]
async fn the_configuration_hub_skips_tabs_the_staff_member_may_not_open(app: Application) {
    assert_test_database().await;
    let staff = support::staff("keeper").await;
    support::grant_permission(
        &staff,
        "config.custom",
        "GET::gp247_admin/config,GET::gp247_admin/config/custom",
    )
    .await;

    app.get("/gp247_admin/config")
        .acting_as(&staff)
        .await
        .assert_redirect_to("/gp247_admin/config/custom");
}
