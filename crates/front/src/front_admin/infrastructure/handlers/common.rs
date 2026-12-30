//! Pieces shared by the front CMS screens (ADR-admin-shell-list-form-protocol): the list query string, the store
//! of a new record, the stores offered to the root administrator, refused fields as validation errors and the
//! redirect back to the saved record's list page.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-006
// @aidlc-story US-FADM-store-content-assignment
// @aidlc-adr ADR-admin-shell-list-form-protocol

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::Translator;
use gp247_core::admin_shell::domain::list_query::{ListParams, ListQuery, ListSpec};
use gp247_core::kernel::StoreId;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, list_pairs, resolve_state, with_query};
use laravel::db::{self, col};
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::front_admin::application::records::{StoreFilter, page_of};
use crate::front_admin::domain::problems::{FieldProblem, FieldRule};

/// List state and the record being edited, from the query string.
#[laravel::query]
pub struct ContentListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    edit: Option<String>,
}

impl ContentListQuery {
    /// The list state resolved against `spec`.
    pub fn resolve(&self, spec: &ListSpec) -> ListQuery {
        spec.resolve(&ListParams {
            q: self.q.as_deref(),
            sort: self.sort.as_deref(),
            dir: self.dir.as_deref(),
            page: self.page,
            per_page: self.per_page,
        })
    }

    /// Id of the record to open, if any.
    pub fn edit(&self) -> Option<&str> {
        self.edit.as_deref().map(str::trim).filter(|id| !id.is_empty())
    }
}

/// Records to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct ContentDeletion {
    /// Ids of the selected rows.
    #[validate(required, max_items(100))]
    pub ids: Vec<String>,
    /// Record open in the panel.
    #[serde(default)]
    pub edit: Option<String>,
    /// List state to come back to.
    #[serde(default)]
    pub list: Option<ListState>,
}

/// Store a list or lookup of the administrator is limited to.
pub fn store_filter(scope: &AdminStore) -> StoreFilter {
    scope.record_filter().cloned()
}

/// Store of a new record: the scope's store, or the existing store the root administrator of a multi-store site
/// chose.
///
/// # Errors
///
/// A `store_id` field error when the root administrator chose no store or one that does not exist; database
/// failures.
pub async fn creation_store(scope: &AdminStore, chosen: Option<&str>, labels: &Translator) -> laravel::Result<StoreId> {
    let refused = |key: &str| {
        let mut errors = InvalidInput::new();
        errors.add("store_id", labels.get(key, &[]));
        laravel::Error::from(errors)
    };
    let store = scope
        .creation_store(chosen)
        .map_err(|_| refused("admin.front_admin.rule.required"))?;
    if &store != scope.store() {
        let id = store.as_str().to_string();
        let exists = db::table("gp247_admin_store").filter(col("id").eq(id)).exists().await?;
        if !exists {
            return Err(refused("admin.front_admin.rule.other_store"));
        }
    }
    Ok(store)
}

/// Store owning a record, from its `store_id` column.
///
/// # Errors
///
/// `404` when the column does not hold a store id (never treated as the root store: that would widen the image
/// rule).
pub fn owner_store(store_id: &str) -> laravel::Result<StoreId> {
    StoreId::parse(store_id).map_err(|_| laravel::abort(404))
}

/// The store whose choices (types, groups, views, folder) the panel offers: the open record's, else the store a
/// new record goes to (none until the root administrator of a multi-store site chooses one).
pub fn panel_store(scope: &AdminStore, editing: Option<&str>) -> Option<StoreId> {
    match editing {
        Some(store_id) => StoreId::parse(store_id).ok(),
        None => (!scope.picker_visible()).then(|| scope.store().clone()),
    }
}

/// A store offered to the root administrator of a multi-store site.
#[derive(Debug, Serialize, db::FromRow)]
pub struct StoreChoice {
    /// Store id.
    pub value: String,
    /// Store code (or id when it has none).
    pub label: String,
}

/// Stores offered when a new record needs one, only to the root administrator of a multi-store site.
///
/// # Errors
///
/// Database failures.
pub async fn store_choices(scope: &AdminStore) -> laravel::Result<Option<Vec<StoreChoice>>> {
    if !scope.picker_visible() {
        return Ok(None);
    }
    let stores = db::query!(
        "SELECT id AS value, COALESCE(NULLIF(code, ''), id) AS label FROM gp247_admin_store WHERE id <> '0' ORDER BY id"
    )
    .select_as::<StoreChoice>()
    .await?;
    Ok(Some(stores))
}

/// Translated message of a refused field.
pub fn rule_message(rule: &FieldRule, labels: &Translator) -> String {
    let key = |name: &str| format!("admin.front_admin.rule.{name}");
    match rule {
        FieldRule::Required => labels.get(&key("required"), &[]),
        FieldRule::TooLong { max } => labels.get(&key("too_long"), &[("max", &max.to_string())]),
        FieldRule::NotSortOrder => labels.get(&key("not_sort_order"), &[]),
        FieldRule::NotAllowed => labels.get(&key("not_allowed"), &[]),
        FieldRule::Taken => labels.get(&key("taken"), &[]),
        FieldRule::OtherStore => labels.get(&key("other_store"), &[]),
        FieldRule::NotMediaPath => labels.get(&key("not_media_path"), &[]),
        FieldRule::OtherStoreFile => labels.get(&key("other_store_file"), &[]),
        FieldRule::AdministratorsOnly => labels.get(&key("administrators_only"), &[]),
        FieldRule::OwnPasswordNeeded => labels.get(&key("own_password_needed"), &[]),
        FieldRule::OwnPasswordWrong => labels.get(&key("own_password_wrong"), &[]),
        FieldRule::NotWebUrl => labels.get(&key("not_web_url"), &[]),
    }
}

/// Every refused field as validation errors (the form shows the first message of each field).
pub fn field_errors(problems: &[FieldProblem], labels: &Translator) -> InvalidInput {
    let mut errors = InvalidInput::new();
    for problem in problems {
        errors.add(problem.field.clone(), rule_message(&problem.rule, labels));
    }
    errors
}

/// The list query posted back by a form, resolved against `spec`.
pub fn posted_list(spec: &ListSpec, state: Option<&ListState>) -> ListQuery {
    resolve_state(spec, state)
}

/// `base` with the list state of `query`, opening `edit` when given.
pub fn list_url(base: &str, query: &ListQuery, edit: Option<String>) -> String {
    with_query(base, &list_pairs(query, edit))
}

/// Page of the list holding `id` (page 1 when the list does not show it).
pub fn page_holding(ids: &[String], query: &ListQuery, id: &str) -> u64 {
    page_of(ids, query.per_page, id).unwrap_or(1)
}

/// Last page of a list of `rows` rows (at least 1).
pub fn last_page(rows: u64, query: &ListQuery) -> u64 {
    rows.div_ceil(query.per_page.max(1)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp247_core::admin_shell::domain::list_query::SortDir;

    #[test]
    fn pages_are_counted_from_the_list() {
        let query = ListQuery {
            keyword: None,
            sort: "sort",
            dir: SortDir::Asc,
            page: 1,
            per_page: 2,
        };
        let ids: Vec<String> = ["a", "b", "c"].map(String::from).into();
        assert_eq!(page_holding(&ids, &query, "c"), 2);
        assert_eq!(page_holding(&ids, &query, "x"), 1);
        assert_eq!(last_page(0, &query), 1);
        assert_eq!(last_page(5, &query), 3);
        assert!(owner_store("garbage").is_err());
        assert_eq!(owner_store("1").unwrap(), StoreId::root());
    }
}
