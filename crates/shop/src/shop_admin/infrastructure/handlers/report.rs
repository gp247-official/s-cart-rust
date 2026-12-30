//! Report screen `report/product` (US-SADM-006): totals, the two charts of the dashboard, the money of the completed
//! orders by currency and the best sellers — of the stores of the administrator, unlike S-Cart PHP, whose totals are those of
//! the whole site.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-006
// @aidlc-story US-SADM-revenue-semantics
// @aidlc-story US-SADM-dashboard-store-scope
// @aidlc-adr ADR-shop-admin-report-figures

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use laravel::inertia::{self, Page, props};
use serde::Serialize;
use serde_json::Value;

use super::common::store_filter;
use crate::shop_admin::application::report::{self, Bar, CurrencyTotal, Seller};
use crate::shop_admin::infrastructure::dashboard::tile;

/// What the screen shows.
///
/// AI-DLC: unit shop-admin · story US-SADM-006
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sales {
    /// The numbers at the top.
    tiles: [Value; 4],
    /// Orders placed by day.
    orders_by_day: Vec<Bar>,
    /// Their value by month.
    value_by_month: Vec<Bar>,
    /// The completed orders by currency.
    completed: Vec<CurrencyTotal>,
    /// The products sold most often.
    best_sellers: Vec<Seller>,
}

/// The figures of the stores in `scope`.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-006
pub async fn sales(scope: &AdminStore) -> laravel::Result<Sales> {
    let filter = store_filter(scope);
    Ok(Sales {
        tiles: [
            tile(
                "admin.dashboard.total_order",
                report::order_count(&filter).await?,
                "/order",
            ),
            tile(
                "admin.report.new_orders",
                report::new_order_count(&filter).await?,
                "/order",
            ),
            tile(
                "admin.dashboard.total_product",
                report::product_count(&filter).await?,
                "/product",
            ),
            tile(
                "admin.dashboard.total_customer",
                report::customer_count(&filter).await?,
                "/customer",
            ),
        ],
        orders_by_day: report::orders_by_day(&filter).await?,
        value_by_month: report::value_by_month(&filter).await?,
        completed: report::completed_by_currency(&filter).await?,
        best_sellers: report::best_sellers(&filter, current_locale().as_str()).await?,
    })
}

/// `GET report/product` — the figures.
///
/// # Errors
///
/// Database, cache or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-006
pub async fn index(scope: AdminStore) -> laravel::Result<Page> {
    let sales = sales(&scope).await?;
    Ok(inertia::render(
        "shop::report/Sales",
        props! {
            "tiles" => sales.tiles,
            "ordersByDay" => sales.orders_by_day,
            "valueByMonth" => sales.value_by_month,
            "completed" => sales.completed,
            "bestSellers" => sales.best_sellers,
        },
    ))
}
