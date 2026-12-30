//! Feature-Test: the dashboard shows the widgets installed crates registered, and the Server info screen lists
//! the GP247 crates of the site at their release numbers, in a fixed order, without leaking the environment.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-005
// @aidlc-story US-UI-009
// @aidlc-story US-admin-shell-server-info-gp247-versions
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-adr ADR-admin-shell-gp247-version-display
// @aidlc-adr ADR-admin-shell-ui-slot-registry
// @aidlc-adr ADR-admin-shell-dashboard-widget-data

mod support;

use std::sync::Arc;

use gp247_core::admin_shell::application::dashboard_data::{WidgetData, widget_data};
use gp247_core::admin_shell::domain::registry::Widget;
use gp247_core::admin_shell::domain::server_info::Gp247Package;
use gp247_core::admin_shell::{AdminUser, admin_slots};
use gp247_core::rbac::domain::decision::AccessRequest;
use gp247_core::rbac::{ActionFence, FenceFuture, action_fences};
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::config::{Config, Env};
use laravel::foundation::ServiceProvider;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const SERVER_INFO: &str = "/gp247_admin/server_info";
const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Shop-like crate: two dashboard widgets and two GP247 crates of its own.
struct ShopProvider;

impl ServiceProvider for ShopProvider {
    /// Registers the widgets and the crates.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config)
            .routes(["orders"])
            .dashboard_widget(
                Widget::new("shop.latest_orders", "shop::LatestOrders", "orders")
                    .width(8)
                    .order(20),
            )
            .dashboard_widget(
                Widget::new("shop.order_totals", "shop::OrderTotals", "orders")
                    .width(4)
                    .order(10),
            )
            .package(Gp247Package::new("gp247-address-vn", "0.3.0"))
            .package(Gp247Package::new("gp247-shop", "1.1.0-beta.1"));
        for data in [
            WidgetData {
                widget: "shop.latest_orders",
                load: |_| Box::pin(async { Err(laravel::Error::msg("the orders cannot be read")) }),
            },
            WidgetData {
                widget: "shop.order_totals",
                load: |scope| Box::pin(async move { Ok(json!({ "store": scope.store().as_str(), "orders": 3 })) }),
            },
        ] {
            widget_data(config, data);
        }
    }
}

/// A crate trying to put the application's own crate into the GP247 block.
struct AppCrateProvider;

impl ServiceProvider for AppCrateProvider {
    /// Declares a crate that is not a GP247 crate.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config).package(Gp247Package::new("s-cart", "1.0.0"));
    }
}

/// Test application with the shop-like crate.
fn with_shop() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(ShopProvider);
        })
        .create()
}

/// Test application with the application's crate declared as a GP247 crate.
fn with_app_crate() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(AppCrateProvider);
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

/// The dashboard lays out the registered widgets in their order and width, and welcomes with the GP247 version.
#[laravel::test(app = with_shop)]
async fn the_dashboard_shows_the_widgets_installed_crates_registered(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let page = app
        .get("/gp247_admin")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_crate_page(&page, "core::Dashboard", env!("CARGO_MANIFEST_DIR"));
    page.equals(
        "widgets",
        json!([
            {"key": "core.alerts", "component": "core::AlertSummary", "width": 12},
            {"key": "shop.order_totals", "component": "shop::OrderTotals", "width": 4},
            {"key": "shop.latest_orders", "component": "shop::LatestOrders", "width": 8}
        ]),
    )
    .equals("app.version", CORE_VERSION);
}

/// The figures come after the page; one that cannot be read is left empty and the others show.
#[laravel::test(app = with_shop)]
async fn the_figures_of_the_widgets_come_after_the_page(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let page = app
        .get("/gp247_admin")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.missing("widgetData");
    page.load_deferred_props().await.equals(
        "widgetData",
        json!({ "shop.latest_orders": null, "shop.order_totals": { "store": "1", "orders": 3 } }),
    );
}

/// A fence that closes the orders for everybody.
struct OrdersClosed;

impl ActionFence for OrdersClosed {
    fn veto<'a>(&'a self, _admin: &'a AdminUser, request: &'a AccessRequest<'a>) -> FenceFuture<'a> {
        Box::pin(async move { Ok(request.path.ends_with("/orders").then(|| "closed".to_string())) })
    }
}

impl ServiceProvider for OrdersClosed {
    fn config(&self, config: &mut Config, _env: &Env) {
        action_fences(config).push(Arc::new(OrdersClosed));
    }
}

/// Test application with the shop-like crate, its screens closed by a fence.
fn with_closed_shop() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(ShopProvider);
            providers.add(OrdersClosed);
        })
        .create()
}

/// A screen closed by a fence gives no figures to the dashboard either.
#[laravel::test(app = with_closed_shop)]
async fn a_fence_keeps_the_figures_of_its_screen(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let page = app
        .get("/gp247_admin")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.load_deferred_props().await.equals("widgetData", json!({}));
}

/// Without any crate registering one, the dashboard has the line of the system alerts alone.
#[laravel::test(app = support::create)]
async fn a_dashboard_without_registered_widgets_has_the_alerts_alone(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.get("/gp247_admin").acting_as(&admin).await.assert_inertia().equals(
        "widgets",
        json!([{"key": "core.alerts", "component": "core::AlertSummary", "width": 12}]),
    );
}

/// The GP247 block lists core, front, shop, mcp first (those installed), then the other GP247 crates A to Z, at
/// the numbers they were released under; the runtime follows.
#[laravel::test(app = with_shop)]
async fn the_server_info_lists_the_gp247_crates_first_in_a_fixed_order(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let page = app
        .get(SERVER_INFO)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_crate_page(&page, "core::system/ServerInfo", env!("CARGO_MANIFEST_DIR"));
    page.equals(
        "gp247",
        json!([
            {"package": "gp247-core", "version": CORE_VERSION},
            {"package": "gp247-shop", "version": "1.1.0-beta.1"},
            {"package": "gp247-address-vn", "version": "0.3.0"}
        ]),
    )
    .equals("runtime.framework", laravel::VERSION)
    .equals("runtime.os", std::env::consts::OS)
    .equals("runtime.arch", std::env::consts::ARCH);
}

/// The screen shows nothing of the environment: no database address, no key, no path of the installation.
#[laravel::test(app = support::create)]
async fn the_server_info_shows_no_secret_and_no_installation_path(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let response = app.get(SERVER_INFO).acting_as(&admin).await;
    response.assert_ok();
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    response
        .assert_dont_see(manifest_dir)
        .assert_dont_see(&manifest_dir.replace('\\', "\\\\"))
        .assert_dont_see(&manifest_dir.replace('\\', "/"));
    for name in ["DATABASE_URL", "APP_KEY"] {
        if let Ok(value) = std::env::var(name)
            && !value.is_empty()
        {
            response.assert_dont_see(&value);
        }
    }
    response
        .assert_inertia()
        .equals("gp247", json!([{"package": "gp247-core", "version": CORE_VERSION}]));
}

/// A guest is sent to sign in before seeing the Server info screen.
#[laravel::test(app = support::create)]
async fn a_guest_cannot_open_the_server_info(app: Application) {
    app.get(SERVER_INFO).await.assert_redirect_to("/gp247_admin/auth/login");
}

/// A crate declaring a crate that is not GP247 (the application's own) stops the application from starting.
#[laravel::test(app = with_app_crate)]
#[should_panic(expected = "package `s-cart` 1.0.0: name must be `gp247-<name>` and version a release number")]
async fn only_gp247_crates_may_enter_the_gp247_block(app: Application) {
    app.boot().await.expect("boot");
}
