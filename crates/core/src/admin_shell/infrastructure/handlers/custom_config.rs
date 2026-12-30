//! Custom config screen (US-UI-005): the list of free key / value rows of the administrator's store and the
//! edit panel beside it, on the list/form protocol (ADR-admin-shell-list-form-protocol): the list state lives in
//! the query string and survives every save (US-AUI-two-panel-state-preservation).
// @aidlc-unit admin-shell
// @aidlc-story US-UI-005
// @aidlc-story US-UI-002
// @aidlc-story US-UI-003
// @aidlc-story US-UI-006
// @aidlc-story US-LW-002
// @aidlc-story US-LW-003
// @aidlc-story US-AUI-two-panel-state-preservation
// @aidlc-story US-admin-shell-list-search-trim
// @aidlc-story US-admin-shell-list-search-scope-hint
// @aidlc-adr ADR-admin-shell-list-form-protocol

use laravel::auth::Auth;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use super::auth::STATUS_FLASH;
use super::config::visible_tabs;
use crate::admin_shell::application::core_config::CUSTOM;
use crate::admin_shell::application::custom_config::{self, CustomProblem, CustomRule, LIST, MAX_DETAIL_LEN};
use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::application::translator::{Translator, translator};
use crate::admin_shell::domain::config_form::MAX_CONFIG_KEY_LEN;
use crate::admin_shell::domain::list_query::{ListParams, ListQuery, SortDir};
use crate::admin_shell::infrastructure::models::AdminUser;

/// List state and the record being edited, from the query string; bad values fall back to the defaults.
#[laravel::query]
pub struct CustomListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    edit: Option<i32>,
}

/// List state a form posts back so the list stays where it was after the save.
#[laravel::input]
pub struct ListState {
    #[serde(default)]
    #[validate(max_length(200))]
    q: Option<String>,
    #[serde(default)]
    #[validate(max_length(50))]
    sort: Option<String>,
    #[serde(default)]
    #[validate(max_length(4))]
    dir: Option<String>,
    #[serde(default)]
    page: Option<u64>,
    #[serde(default)]
    per_page: Option<u64>,
}

/// A new row.
#[laravel::input]
#[validate(authenticated)]
pub struct NewCustomConfig {
    #[serde(default)]
    #[validate(max_length(200))]
    key: String,
    #[serde(default)]
    #[validate(max_length(65535))]
    value: String,
    #[serde(default)]
    #[validate(max_length(800))]
    detail: String,
    #[serde(default)]
    list: Option<ListState>,
}

/// New value and description of a row.
#[laravel::input]
#[validate(authenticated)]
pub struct CustomConfigChange {
    #[serde(default)]
    #[validate(max_length(65535))]
    value: String,
    #[serde(default)]
    #[validate(max_length(800))]
    detail: String,
    #[serde(default)]
    list: Option<ListState>,
}

/// Rows to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct CustomConfigDeletion {
    #[validate(required, max_items(100))]
    ids: Vec<i32>,
    #[serde(default)]
    edit: Option<i32>,
    #[serde(default)]
    list: Option<ListState>,
}

/// A column heading.
#[derive(Debug, Serialize)]
struct ColumnView {
    key: &'static str,
    label: String,
    sortable: bool,
}

/// The list state as the page and the redirects carry it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StateView {
    q: String,
    sort: &'static str,
    dir: SortDir,
    page: u64,
    per_page: u64,
}

impl From<&ListQuery> for StateView {
    /// State of a resolved query.
    fn from(query: &ListQuery) -> Self {
        Self {
            q: query.keyword.clone().unwrap_or_default(),
            sort: query.sort,
            dir: query.dir,
            page: query.page,
            per_page: query.per_page,
        }
    }
}

/// Resolves posted list state, page 1 until the saved record's page is known.
fn resolve_state(state: Option<&ListState>) -> ListQuery {
    let state = state.map_or_else(ListParams::default, |state| ListParams {
        q: state.q.as_deref(),
        sort: state.sort.as_deref(),
        dir: state.dir.as_deref(),
        page: state.page,
        per_page: state.per_page,
    });
    LIST.resolve(&state)
}

/// URL of the list in state `query`, editing `edit` when given.
fn list_url(query: &ListQuery, edit: Option<i32>) -> laravel::Result<String> {
    let dir = match query.dir {
        SortDir::Asc => "asc",
        SortDir::Desc => "desc",
    };
    let q = query.keyword.clone().unwrap_or_default();
    Ok(match edit {
        Some(id) => route!(
            index,
            q = q,
            sort = query.sort,
            dir = dir,
            page = query.page,
            per_page = query.per_page,
            edit = id
        )?,
        None => route!(
            index,
            q = q,
            sort = query.sort,
            dir = dir,
            page = query.page,
            per_page = query.per_page
        )?,
    })
}

/// The screen: a page of rows matching the keyword, and the edit panel when `edit` names a row of this store.
///
/// # Errors
///
/// Database, registry or translation failures.
///
/// AI-DLC: unit admin-shell · story US-UI-002
pub async fn index(
    Query(params): Query<CustomListQuery>,
    store: AdminStore,
    auth: Auth<AdminUser>,
) -> laravel::Result<Page> {
    let query = LIST.resolve(&ListParams {
        q: params.q.as_deref(),
        sort: params.sort.as_deref(),
        dir: params.dir.as_deref(),
        page: params.page,
        per_page: params.per_page,
    });
    let labels = translator().await?;
    let rows = custom_config::list(store.store(), &query).await?.with_query_string();
    let editing = match params.edit {
        Some(id) => custom_config::find(store.store(), id).await?,
        None => None,
    };
    let edit_missing = editing_missing(params.edit, &editing);
    let columns: Vec<ColumnView> = LIST
        .columns
        .iter()
        .map(|column| ColumnView {
            key: column.key,
            label: labels.get(column.label, &[]),
            sortable: column.sortable,
        })
        .collect();
    let search_columns = LIST
        .search_columns()
        .map(|column| labels.get(column.label, &[]))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(inertia::render(
        "core::config/CustomConfig",
        props! {
            "tabs" => visible_tabs(&auth, &labels).await?,
            "active" => CUSTOM,
            "title" => labels.get("admin.cfg_custom", &[]),
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns,
            "searchHint" => labels.get("admin.search.in", &[("columns", &search_columns)]),
            "noResult" => match &query.keyword {
                Some(keyword) => {
                    labels.get("admin.search.no_result", &[("keyword", keyword), ("columns", &search_columns)])
                }
                None => labels.get("admin.no_records", &[]),
            },
            "editing" => editing,
            "editMissing" => edit_missing,
            "limits" => props! { "key" => MAX_CONFIG_KEY_LEN, "detail" => MAX_DETAIL_LEN },
        },
    ))
}

/// Whether the record asked for is not in this store.
fn editing_missing<T>(asked: Option<i32>, found: &Option<T>) -> bool {
    asked.is_some() && found.is_none()
}

/// Adds a row and opens it in the edit panel, on the list page that holds it.
///
/// # Errors
///
/// Field errors (empty or malformed key, key already used in this store, too long); database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-005
pub async fn store(store: AdminStore, Valid(input): Valid<NewCustomConfig>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let id = match custom_config::create(store.store(), &input.key, &input.value, &input.detail).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    redirect_to_record(store.store(), resolve_state(input.list.as_ref()), id).await
}

/// Saves the value and description of row `id`; the list stays on the row's page.
///
/// # Errors
///
/// `404` for a row outside this store; field errors; database failures.
///
/// AI-DLC: unit admin-shell · story US-AUI-two-panel-state-preservation
pub async fn update(
    Params(id): Params<i32>,
    store: AdminStore,
    Valid(input): Valid<CustomConfigChange>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    if let Err(problems) = custom_config::update(store.store(), id, &input.value, &input.detail).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    redirect_to_record(store.store(), resolve_state(input.list.as_ref()), id).await
}

/// Deletes the selected rows of this store and reports how many went; the list stays on its page (the last one
/// when that page is gone) with the open row still open unless it was deleted.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit admin-shell · story US-UI-006
pub async fn destroy(store: AdminStore, Valid(input): Valid<CustomConfigDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let deleted = custom_config::delete(store.store(), &input.ids).await?;
    let message = if input.ids.len() > 1 {
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())])
    } else {
        labels.get("action.delete_success", &[])
    };
    inertia::flash(STATUS_FLASH, message)?;
    let mut query = resolve_state(input.list.as_ref());
    query.page = query.page.min(custom_config::last_page(store.store(), &query).await?);
    let edit = match input.edit.filter(|id| !input.ids.contains(id)) {
        Some(id) => custom_config::find(store.store(), id).await?.map(|_| id),
        None => None,
    };
    Ok(Redirect::to(list_url(&query, edit)?))
}

/// Redirects to the list page holding row `id`, with the row open; without the keyword when it hides the row.
async fn redirect_to_record(
    store: &crate::kernel::StoreId,
    mut query: ListQuery,
    id: i32,
) -> laravel::Result<Redirect> {
    let page = match custom_config::page_of(store, &query, id).await? {
        Some(page) => page,
        None => {
            query.keyword = None;
            custom_config::page_of(store, &query, id).await?.unwrap_or(1)
        }
    };
    query.page = page;
    Ok(Redirect::to(list_url(&query, Some(id))?))
}

/// Translated error of every refused field.
fn field_errors(problems: &[CustomProblem], labels: &Translator) -> InvalidInput {
    let mut errors = InvalidInput::new();
    for problem in problems {
        let message = match problem.rule {
            CustomRule::Empty => labels.get("admin.not_empty", &[]),
            CustomRule::BadKey => labels.get("admin.config.rule.bad_key", &[]),
            CustomRule::Taken => labels.get("admin.admin_custom_config.key_exist", &[]),
            CustomRule::TooLong { max } => labels.get("admin.config.rule.too_long", &[("max", &max.to_string())]),
        };
        errors.add(problem.field.name(), message);
    }
    errors
}
