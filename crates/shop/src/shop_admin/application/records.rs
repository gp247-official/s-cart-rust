//! Pieces shared by the catalog services: store scope of a query, the list page queries, alias uniqueness and the
//! active languages (ADR-shop-admin-catalog-store-integrity).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-catalog-store-integrity

use gp247_core::admin_shell::domain::list_query::{ListQuery, SortDir};
use gp247_core::kernel::StoreId;
use laravel::db::{self, col};

/// Store a list or a lookup is limited to; `None` shows every store (root administrator, single-store site).
pub type StoreFilter = Option<StoreId>;

/// `rows` limited to `filter` on `column` (`store_id` of the table, or of its alias in a join).
pub fn scoped(rows: db::Builder, column: &'static str, filter: &StoreFilter) -> db::Builder {
    rows.filter(col(column).eq_if_some(filter.as_ref().map(|store| store.as_str().to_string())))
}

/// `rows` ordered as the list asks, then by `key`.
pub fn ordered(rows: db::Builder, query: &ListQuery, key: &'static str) -> db::Builder {
    let order = match query.dir {
        SortDir::Asc => col(query.sort).asc(),
        SortDir::Desc => col(query.sort).desc(),
    };
    rows.order_by(order).order_by(col(key).asc())
}

/// Whether another row of `table` (not `except`) already uses `alias`.
///
/// # Errors
///
/// Database failures.
pub async fn alias_taken(table: &'static str, alias: &str, except: Option<&str>) -> laravel::Result<bool> {
    db::table(table)
        .filter(col("alias").eq(alias.to_string()))
        .when_some(except.map(str::to_string), |rows, id| {
            rows.filter(db::raw!("id::text <> {id}"))
        })
        .exists()
        .await
}

/// An active admin language.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, db::FromRow)]
pub struct Language {
    /// Code (`en`, `vi`…).
    pub code: String,
    /// Name shown on the tab.
    pub name: String,
}

/// The active admin languages, in screen order (the first one names generated aliases).
///
/// # Errors
///
/// Database failures.
pub async fn active_languages() -> laravel::Result<Vec<Language>> {
    db::query!("SELECT code, name FROM gp247_admin_language WHERE status = 1 ORDER BY sort, id")
        .select_as::<Language>()
        .await
}

/// Store of row `id` of `table` (`None` when the row does not exist).
///
/// # Errors
///
/// Database failures.
pub async fn store_of(table: &'static str, id: &str) -> laravel::Result<Option<String>> {
    let id = id.to_string();
    db::table(table)
        .filter(db::raw!("id::text = {id}"))
        .value::<String>("store_id")
        .await
}

/// Ids among `ids` that exist in `table` and that `filter` lets the administrator touch.
///
/// # Errors
///
/// Database failures.
pub async fn visible_ids(table: &'static str, ids: &[String], filter: &StoreFilter) -> laravel::Result<Vec<String>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids = ids.to_vec();
    Ok(scoped(
        db::table(table).filter(db::raw!("id::text in ({...ids})")),
        "store_id",
        filter,
    )
    .select([db::raw!("id::text").alias("id")])
    .get::<IdRow>()
    .await?
    .into_iter()
    .map(|row| row.id)
    .collect())
}

/// An id read as text (tables keyed by `serial` or `varchar`).
#[derive(Debug, db::FromRow)]
pub struct IdRow {
    /// The id.
    pub id: String,
}

/// The list page holding `id` among the listed `ids`, or `None` when the list does not show it.
pub fn page_of(ids: &[String], per_page: u64, id: &str) -> Option<u64> {
    ids.iter()
        .position(|candidate| candidate == id)
        .and_then(|position| u64::try_from(position).ok())
        .map(|position| position / per_page.max(1) + 1)
}
