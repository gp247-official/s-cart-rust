//! The list / panel screen shared by banner types and link groups: a code and a name per store. The two route
//! modules pass their table and page.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-003
// @aidlc-story US-FADM-store-content-assignment

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, StateView, columns, search_texts};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::common::{
    ContentDeletion, ContentListQuery, creation_store, field_errors, last_page, list_url, page_holding, posted_list,
    store_choices, store_filter,
};
use crate::front_admin::application::code_groups::{self, CodeInput, CodeTable, NAME_MAX};

/// A code and a name as the form posts them.
#[laravel::input]
#[validate(authenticated)]
pub struct CodeForm {
    #[serde(default)]
    #[validate(max_length(1000))]
    code: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
}

impl CodeForm {
    /// The service input.
    fn input(&self) -> CodeInput {
        CodeInput {
            code: self.code.clone().unwrap_or_default(),
            name: self.name.clone().unwrap_or_default(),
        }
    }
}

/// The screen of `table`, rendered as Inertia page `page`.
///
/// # Errors
///
/// Database or translation failures.
pub async fn index(
    table: &CodeTable,
    page: &'static str,
    params: &ContentListQuery,
    scope: &AdminStore,
) -> laravel::Result<Page> {
    let spec = table.list();
    let query = params.resolve(&spec);
    let filter = store_filter(scope);
    let labels = translator().await?;
    let rows = code_groups::list(table, &query, &filter).await?.with_query_string();
    let editing = match params.edit() {
        Some(id) => code_groups::find(table, id, &filter).await?,
        None => None,
    };
    let (search_hint, no_result) = search_texts(&spec, &query, &labels);
    Ok(inertia::render(
        page,
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&spec, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "editing" => editing,
            "stores" => store_choices(scope).await?,
            "limits" => props! { "code" => table.code_max, "name" => NAME_MAX },
        },
    ))
}

/// Adds a row and opens it on the list page that holds it.
///
/// # Errors
///
/// Field errors; database failures.
pub async fn store(table: &CodeTable, base: &str, scope: &AdminStore, form: &CodeForm) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let store = creation_store(scope, form.store_id.as_deref(), &labels).await?;
    let id = match code_groups::create(table, &store, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    back_to(table, base, scope, form.list.as_ref(), id).await
}

/// Saves row `id`; the list stays on its page.
///
/// # Errors
///
/// `404` for a row outside the administrator's stores; field errors; database failures.
pub async fn update(
    table: &CodeTable,
    base: &str,
    id: &str,
    scope: &AdminStore,
    form: &CodeForm,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(current) = code_groups::find(table, id, &store_filter(scope)).await? else {
        return Err(laravel::abort(404));
    };
    if let Err(problems) = code_groups::update(table, &current, &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    back_to(table, base, scope, form.list.as_ref(), current.id.to_string()).await
}

/// Deletes the selected rows the administrator may touch.
///
/// # Errors
///
/// Database or translation failures.
pub async fn destroy(
    table: &CodeTable,
    base: &str,
    scope: &AdminStore,
    form: &ContentDeletion,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let filter = store_filter(scope);
    let deleted = code_groups::delete(table, &form.ids, &filter).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let spec = table.list();
    let mut query = posted_list(&spec, form.list.as_ref());
    query.page = query
        .page
        .min(last_page(code_groups::count(table, &query, &filter).await?, &query));
    let edit = match form.edit.clone().filter(|id| !form.ids.contains(id)) {
        Some(id) => code_groups::find(table, &id, &filter)
            .await?
            .map(|row| row.id.to_string()),
        None => None,
    };
    Ok(Redirect::to(list_url(base, &query, edit)))
}

/// Redirects to the list page holding row `id`, with the row open.
async fn back_to(
    table: &CodeTable,
    base: &str,
    scope: &AdminStore,
    state: Option<&ListState>,
    id: String,
) -> laravel::Result<Redirect> {
    let filter = store_filter(scope);
    let spec = table.list();
    let mut query = posted_list(&spec, state);
    let mut ids = code_groups::listed_ids(table, &query, &filter).await?;
    if !ids.contains(&id) {
        query.keyword = None;
        ids = code_groups::listed_ids(table, &query, &filter).await?;
    }
    query.page = page_holding(&ids, &query, &id);
    Ok(Redirect::to(list_url(base, &query, Some(id))))
}
