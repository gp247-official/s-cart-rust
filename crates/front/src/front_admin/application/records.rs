//! Pieces shared by the front CMS services: the store scope of a query, list ordering, the ids an administrator
//! may touch, the list page of a record and the active languages (ADR-admin-shell-list-form-protocol §5).
// @aidlc-unit front-admin
// @aidlc-story US-FADM-store-single-owner
// @aidlc-adr ADR-admin-shell-list-form-protocol

use gp247_core::admin_shell::domain::list_query::{ListQuery, SortDir};
use gp247_core::kernel::StoreId;
use laravel::db::{self, col};

/// Store a list or a lookup is limited to; `None` shows every store (root administrator, single-store site).
pub type StoreFilter = Option<StoreId>;

/// `rows` limited to `filter` on `column`.
pub fn scoped(rows: db::Builder, column: &'static str, filter: &StoreFilter) -> db::Builder {
    rows.filter(col(column).eq_if_some(filter.as_ref().map(|store| store.as_str().to_string())))
}

/// `rows` ordered as the list asks, then by `key` in the same direction (PHP tie-break).
pub fn ordered(rows: db::Builder, query: &ListQuery, key: &'static str) -> db::Builder {
    match query.dir {
        SortDir::Asc => rows.order_by(col(query.sort).asc()).order_by(col(key).asc()),
        SortDir::Desc => rows.order_by(col(query.sort).desc()).order_by(col(key).desc()),
    }
}

/// An id read as text (tables keyed by `serial` or `varchar`).
#[derive(Debug, db::FromRow)]
pub struct IdRow {
    /// The id.
    pub id: String,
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

/// Deletes the custom field values of rows `ids` of `table` (PHP `deleting` hooks: details joined to fields whose
/// `type` is the table name).
///
/// # Errors
///
/// Database failures.
pub async fn delete_custom_fields(table: &'static str, ids: &[String]) -> laravel::Result<u64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let ids = ids.to_vec();
    db::query!(
        "DELETE FROM gp247_admin_custom_field_detail WHERE rel_id IN ({...ids})
         AND custom_field_id IN (SELECT id FROM gp247_admin_custom_field WHERE type = {table})"
    )
    .update()
    .await
}

/// The list page holding `id` among the listed `ids`, or `None` when the list does not show it.
pub fn page_of(ids: &[String], per_page: u64, id: &str) -> Option<u64> {
    ids.iter()
        .position(|candidate| candidate == id)
        .and_then(|position| u64::try_from(position).ok())
        .map(|position| position / per_page.max(1) + 1)
}

/// An active admin language.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, db::FromRow)]
pub struct Language {
    /// Code (`en`, `vi`…).
    pub code: String,
    /// Name shown on the tab.
    pub name: String,
}

/// The active languages, in screen order.
///
/// # Errors
///
/// Database failures.
pub async fn active_languages() -> laravel::Result<Vec<Language>> {
    db::query!("SELECT code, name FROM gp247_admin_language WHERE status = 1 ORDER BY sort, id")
        .select_as::<Language>()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_found_on_its_page() {
        let ids: Vec<String> = ["a", "b", "c", "d", "e"].map(String::from).into();
        assert_eq!(page_of(&ids, 2, "e"), Some(3));
        assert_eq!(page_of(&ids, 2, "a"), Some(1));
        assert_eq!(page_of(&ids, 2, "zz"), None);
        assert_eq!(page_of(&ids, 0, "b"), Some(2));
    }
}
