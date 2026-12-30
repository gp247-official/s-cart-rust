//! The shop on the first page of the admin area, and its report screen (S-Cart PHP blocks `top_info`, `order_month`,
//! `order_year`, `new_order`, `new_customer` and the path `report/product`). A block shows to whoever may open the list
//! behind it; the figures are those of the stores the administrator works on.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-006
// @aidlc-story US-SADM-dashboard-store-scope
// @aidlc-story US-AUI-005
// @aidlc-adr ADR-shop-admin-report-figures
// @aidlc-adr ADR-admin-shell-dashboard-widget-data

use gp247_core::admin_shell::application::dashboard_data::{WidgetData, widget_data};
use gp247_core::admin_shell::application::registry::admin_slots;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::domain::registry::{MenuItem, Widget};
use gp247_core::admin_shell::infrastructure::routes::mount_admin;
use laravel::config::Config;
use laravel::container::Registrar;
use serde_json::{Value, json};

use super::handlers::common::store_filter;
use super::handlers::report as screen;
use crate::shop_admin::application::order::settings::OrderSettings;
use crate::shop_admin::application::report;

/// Path of the report screen (S-Cart PHP).
pub const REPORT_PATH: &str = "report/product";
/// Menu group of the reports.
const MENU_GROUP: &str = "shop_report";

/// The blocks: key, component, path whose permission they need, columns, where the figures come from.
const BLOCKS: [(&str, &str, &str, u8, WidgetData); 7] = [
    block("shop.total_orders", "shop::FigureTile", "order", 4, |scope| {
        Box::pin(total_orders(scope))
    }),
    block("shop.total_products", "shop::FigureTile", "product", 4, |scope| {
        Box::pin(total_products(scope))
    }),
    block("shop.total_customers", "shop::FigureTile", "customer", 4, |scope| {
        Box::pin(total_customers(scope))
    }),
    block("shop.orders_by_day", "shop::OrdersByDay", "order", 6, |scope| {
        Box::pin(orders_by_day(scope))
    }),
    block("shop.value_by_month", "shop::ValueByMonth", "order", 6, |scope| {
        Box::pin(value_by_month(scope))
    }),
    block("shop.newest_orders", "shop::NewestOrders", "order", 12, |scope| {
        Box::pin(newest_orders(scope))
    }),
    block(
        "shop.newest_customers",
        "shop::NewestCustomers",
        "customer",
        12,
        |scope| Box::pin(newest_customers(scope)),
    ),
];

/// One entry of [`BLOCKS`].
const fn block(
    key: &'static str,
    component: &'static str,
    path: &'static str,
    width: u8,
    load: fn(AdminStore) -> gp247_core::admin_shell::application::dashboard_data::WidgetFuture,
) -> (&'static str, &'static str, &'static str, u8, WidgetData) {
    (key, component, path, width, WidgetData { widget: key, load })
}

/// Declares the blocks, the report screen and its menu entry.
///
/// AI-DLC: unit shop-admin · story US-SADM-007
pub fn declare(config: &mut Config) {
    let slots = admin_slots(config);
    slots.routes([REPORT_PATH]);
    slots.menu(
        MenuItem::group(MENU_GROUP, "admin.menu_titles.ADMIN_SHOP_REPORT")
            .icon("chart")
            .order(280),
    );
    slots.menu(
        MenuItem::link(
            format!("{MENU_GROUP}.product"),
            "admin.menu_titles.report_product",
            REPORT_PATH,
        )
        .parent(MENU_GROUP)
        .icon("chart")
        .order(10),
    );
    for (order, (key, component, path, width, _)) in (10..).zip(BLOCKS) {
        slots.dashboard_widget(Widget::new(key, component, path).width(width).order(order));
    }
    for (.., data) in BLOCKS {
        widget_data(config, data);
    }
}

/// Mounts the report screen.
pub fn mount(app: &mut Registrar, enabled: bool) {
    mount_admin(
        app,
        enabled,
        |_| {},
        |route| {
            route.get("/report/product", screen::index);
        },
    );
}

/// A number with its name and the list behind it.
pub fn tile(label: &str, value: u64, path: &str) -> Value {
    json!({ "label": label, "value": value, "path": path })
}

async fn total_orders(scope: AdminStore) -> laravel::Result<Value> {
    let orders = report::order_count(&store_filter(&scope)).await?;
    Ok(tile("admin.dashboard.total_order", orders, "/order"))
}

async fn total_products(scope: AdminStore) -> laravel::Result<Value> {
    let products = report::product_count(&store_filter(&scope)).await?;
    Ok(tile("admin.dashboard.total_product", products, "/product"))
}

async fn total_customers(scope: AdminStore) -> laravel::Result<Value> {
    let customers = report::customer_count(&store_filter(&scope)).await?;
    Ok(tile("admin.dashboard.total_customer", customers, "/customer"))
}

async fn orders_by_day(scope: AdminStore) -> laravel::Result<Value> {
    Ok(json!(report::orders_by_day(&store_filter(&scope)).await?))
}

async fn value_by_month(scope: AdminStore) -> laravel::Result<Value> {
    Ok(json!(report::value_by_month(&store_filter(&scope)).await?))
}

async fn newest_orders(scope: AdminStore) -> laravel::Result<Value> {
    let (mut orders, statuses) = report::newest_orders(&store_filter(&scope)).await?;
    let email = OrderSettings::load(scope.store()).await?.shows("email");
    if !email {
        orders.iter_mut().for_each(|order| order.email = None);
    }
    Ok(json!({ "orders": orders, "statuses": statuses, "email": email }))
}

async fn newest_customers(scope: AdminStore) -> laravel::Result<Value> {
    let email = OrderSettings::load(scope.store()).await?.shows("email");
    let customers = report::newest_customers(&store_filter(&scope), email).await?;
    Ok(json!({ "customers": customers, "email": email }))
}
