//! Sales figures, in one place for the dashboard and the report screen. They answer different questions, and say which:
//! the charts show the value of the orders **placed**, by the day they were placed, without the canceled and failed ones,
//! in the base currency; the table by currency shows the **completed** orders in their own currency.
//!
//! Every figure is limited to the stores of the administrator (`StoreFilter`; the root administrator has them all).
//! Days are those of UTC, as everywhere in the admin area.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-006
// @aidlc-story US-SADM-revenue-semantics
// @aidlc-story US-SADM-dashboard-store-scope
// @aidlc-adr ADR-shop-admin-report-figures

use laravel::db::{self, col};
use laravel::numeric::Decimal;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::compat_foundation::application::currency_rebase::changes;
use crate::shop_admin::application::order::queries::{self, OrderMoney, OrderRow, StatusTable};
use crate::shop_admin::application::records::{StoreFilter, scoped};
use crate::shop_admin::domain::order::status::{CANCELED, DONE, FAILED, NEW};
use crate::shop_admin::domain::report::{days, filled, first_day, first_month, months, stretches};

/// Rows of the short lists (S-Cart PHP).
const SHORT_LIST: u64 = 10;

/// A bar of a chart.
///
/// AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bar {
    /// The day (`2026-12-27`) or month (`2026-12`).
    pub label: String,
    /// How high it is.
    pub value: String,
    /// The value as people read it.
    pub text: String,
}

/// The money of the completed orders in one currency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CurrencyTotal {
    /// Currency of the orders.
    pub currency: String,
    /// Their total, in that currency.
    pub total: String,
    /// How many they are.
    pub orders: i64,
}

/// A product and how often it was sold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Seller {
    /// Product id.
    pub id: String,
    /// SKU.
    pub sku: String,
    /// Name in the language of the administrator, else the alias.
    pub name: String,
    /// Units sold.
    pub sold: String,
}

/// A customer of the short list.
#[derive(Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct NewCustomer {
    /// Customer id.
    pub id: String,
    /// First and last name.
    pub name: String,
    /// E-mail address, when the store asks for it.
    pub email: Option<String>,
    /// Address parts joined.
    pub address: String,
    /// Signed up at, `YYYY-MM-DD HH:MM:SS`.
    pub created_at: String,
}

impl std::fmt::Debug for NewCustomer {
    /// Names the customer by id only: a log line must never carry personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NewCustomer")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The store of `filter` as a query takes it.
fn store_of(filter: &StoreFilter) -> Option<String> {
    filter.as_ref().map(|store| store.as_str().to_string())
}

/// How many orders there are.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-dashboard-store-scope
pub async fn order_count(filter: &StoreFilter) -> laravel::Result<u64> {
    scoped(db::table("gp247_shop_order"), "store_id", filter).count().await
}

/// How many orders nobody has looked at yet.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-006
pub async fn new_order_count(filter: &StoreFilter) -> laravel::Result<u64> {
    scoped(db::table("gp247_shop_order"), "store_id", filter)
        .filter(col("status").eq(NEW))
        .count()
        .await
}

/// How many products there are, shown in the shop or not.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-dashboard-store-scope
pub async fn product_count(filter: &StoreFilter) -> laravel::Result<u64> {
    scoped(db::table("gp247_shop_product"), "store_id", filter)
        .count()
        .await
}

/// How many customers have an account.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-dashboard-store-scope
pub async fn customer_count(filter: &StoreFilter) -> laravel::Result<u64> {
    scoped(db::table("gp247_shop_customer"), "store_id", filter)
        .count()
        .await
}

/// Orders placed on each day of the last month, without the canceled and failed ones.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
pub async fn orders_by_day(filter: &StoreFilter) -> laravel::Result<Vec<Bar>> {
    let (store, today) = (store_of(filter), laravel::time::today());
    let from = first_day(today).to_string();
    let found = db::query!(
        "SELECT to_char(created_at, 'YYYY-MM-DD') AS label, COUNT(*)::numeric AS value FROM gp247_shop_order
         WHERE created_at >= CAST({from} AS date) AND status NOT IN ({CANCELED}, {FAILED})
           AND ({store}::text IS NULL OR store_id = {store}::text)
         GROUP BY 1"
    )
    .select_as::<(String, Decimal)>()
    .await?;
    Ok(filled(days(today), found)
        .into_iter()
        .map(|(label, value)| Bar {
            label,
            text: value.to_string(),
            value: value.to_string(),
        })
        .collect())
}

/// Value of the orders placed in each of the last 13 months, in the base currency, without the canceled and failed ones.
///
/// An order without a rate counts as one in the base currency (S-Cart PHP ADR `shop-admin_revenue-semantics`): leaving it
/// out would be further from the truth.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
pub async fn value_by_month(filter: &StoreFilter) -> laravel::Result<Vec<Bar>> {
    let (store, today) = (store_of(filter), laravel::time::today());
    let from = first_month(today).to_string();
    // WHY: an order keeps the rate against the base currency of its day. Summed as they are, the orders before and after a
    // change would be added up in two currencies.
    let changes: Vec<(String, Decimal)> = changes()
        .await?
        .into_iter()
        .map(|change| (change.at, change.factor))
        .collect();
    let (mut starts, mut ends, mut factors) = (Vec::new(), Vec::new(), Vec::new());
    for stretch in stretches(&changes) {
        starts.push(stretch.from);
        ends.push(stretch.until);
        factors.push(stretch.factor.to_string());
    }
    let found = db::query!(
        "SELECT to_char(created_at, 'YYYY-MM') AS label,
                SUM(COALESCE(total, 0) / COALESCE(NULLIF(exchange_rate, 0), 1) * base.factor::numeric) AS value
         FROM gp247_shop_order
         JOIN unnest(ARRAY[{...starts}]::text[], ARRAY[{...ends}]::text[], ARRAY[{...factors}]::text[]) AS base(starts, ends, factor)
              ON created_at >= base.starts::timestamp AND created_at < base.ends::timestamp
         WHERE created_at >= CAST({from} AS date) AND status NOT IN ({CANCELED}, {FAILED})
           AND ({store}::text IS NULL OR store_id = {store}::text)
         GROUP BY 1"
    )
    .select_as::<(String, Decimal)>()
    .await?;
    let money = OrderMoney::load().await?;
    Ok(filled(months(today), found)
        .into_iter()
        .map(|(label, value)| Bar {
            label,
            text: money.in_base(&value),
            value: value.to_string(),
        })
        .collect())
}

/// Money of the completed orders by the currency they were placed in, never converted.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
pub async fn completed_by_currency(filter: &StoreFilter) -> laravel::Result<Vec<CurrencyTotal>> {
    let store = store_of(filter);
    let found = db::query!(
        "SELECT currency, SUM(COALESCE(total, 0)) AS total, COUNT(*) AS orders FROM gp247_shop_order
         WHERE status = {DONE} AND ({store}::text IS NULL OR store_id = {store}::text)
         GROUP BY currency ORDER BY COUNT(*) DESC, currency"
    )
    .select_as::<(String, Decimal, i64)>()
    .await?;
    let money = OrderMoney::load().await?;
    Ok(found
        .into_iter()
        .map(|(currency, total, orders)| CurrencyTotal {
            total: money.shown(&currency, &total, true),
            currency,
            orders,
        })
        .collect())
}

/// Sales of the orders placed on the days from `from` to `to`, both included.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-sales-summary
#[derive(Debug, Clone)]
pub struct SalesOfDays {
    /// Completed orders by the currency they were placed in, never converted: `(currency, total, orders)`.
    pub completed: Vec<(String, Decimal, i64)>,
    /// How many orders are in each status: `(status, orders)`.
    pub by_status: Vec<(i32, i64)>,
    /// Best-selling products of the completed orders: `(product id, sku, name, units)`.
    pub best_sellers: Vec<(String, String, String, Decimal)>,
}

/// The sales of the orders placed from `from` to `to`, with the `top` products sold most. Money counts once an order is
/// completed, as in [`completed_by_currency`].
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-sales-summary
pub async fn sales_of_days(filter: &StoreFilter, from: Date, to: Date, top: i64) -> laravel::Result<SalesOfDays> {
    let store = store_of(filter);
    let store = store.as_deref();
    let (from, to) = (from.to_string(), to.to_string());
    let completed = db::query!(
        "SELECT currency, SUM(COALESCE(total, 0)) AS total, COUNT(*) AS orders FROM gp247_shop_order
         WHERE status = {DONE} AND ({store}::text IS NULL OR store_id = {store}::text)
           AND created_at >= {from}::text::date AND created_at < {to}::text::date + 1
         GROUP BY currency ORDER BY COUNT(*) DESC, currency"
    )
    .select_as::<(String, Decimal, i64)>()
    .await?;
    let by_status = db::query!(
        "SELECT status, COUNT(*) FROM gp247_shop_order
         WHERE ({store}::text IS NULL OR store_id = {store}::text)
           AND created_at >= {from}::text::date AND created_at < {to}::text::date + 1
         GROUP BY status ORDER BY status"
    )
    .select_as::<(i32, i64)>()
    .await?;
    let best_sellers = db::query!(
        "SELECT d.product_id, COALESCE(d.sku, ''), COALESCE(MAX(d.name), ''), SUM(d.qty)::numeric AS units
         FROM gp247_shop_order_detail d JOIN gp247_shop_order o ON o.id = d.order_id
         WHERE o.status = {DONE} AND ({store}::text IS NULL OR o.store_id = {store}::text)
           AND o.created_at >= {from}::text::date AND o.created_at < {to}::text::date + 1
         GROUP BY d.product_id, d.sku ORDER BY units DESC, d.product_id LIMIT {top}"
    )
    .select_as::<(String, String, String, Decimal)>()
    .await?;
    Ok(SalesOfDays {
        completed,
        by_status,
        best_sellers,
    })
}

/// The products sold most often.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-006
pub async fn best_sellers(filter: &StoreFilter, locale: &str) -> laravel::Result<Vec<Seller>> {
    let store = store_of(filter);
    let limit = SHORT_LIST;
    db::query!(
        "SELECT p.id, COALESCE(p.sku, '') AS sku,
                COALESCE((SELECT NULLIF(d.name, '') FROM gp247_shop_product_description d
                          WHERE d.product_id = p.id AND d.lang = {locale}), p.alias, '') AS name,
                trim_scale(p.sold::numeric)::text AS sold
         FROM gp247_shop_product p
         WHERE p.sold > 0 AND ({store}::text IS NULL OR p.store_id = {store}::text)
         ORDER BY p.sold DESC, p.id LIMIT {limit}"
    )
    .select_as::<Seller>()
    .await
}

/// The newest orders, as the order list shows them, with the names of the statuses.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-dashboard-store-scope
pub async fn newest_orders(filter: &StoreFilter) -> laravel::Result<(Vec<OrderRow>, Vec<(i32, String)>)> {
    let rows = queries::newest(filter, SHORT_LIST).await?;
    Ok((rows, queries::statuses(StatusTable::Order).await?))
}

/// The newest customers; `email` says whether the store asks for the address.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-dashboard-store-scope
pub async fn newest_customers(filter: &StoreFilter, email: bool) -> laravel::Result<Vec<NewCustomer>> {
    let store = store_of(filter);
    let limit = SHORT_LIST;
    db::query!(
        "SELECT id, trim(concat_ws(' ', first_name, last_name)) AS name,
                CASE WHEN {email} THEN email END AS email,
                trim(concat_ws(', ', NULLIF(city, ''), NULLIF(district, ''), NULLIF(ward, ''), NULLIF(address1, ''), NULLIF(address2, ''), NULLIF(address3, ''))) AS address,
                COALESCE(to_char(c.created_at, 'YYYY-MM-DD HH24:MI:SS'), '') AS created_at
         FROM gp247_shop_customer c
         WHERE ({store}::text IS NULL OR store_id = {store}::text)
         ORDER BY c.created_at DESC NULLS LAST, id LIMIT {limit}"
    )
    .select_as::<NewCustomer>()
    .await
}
