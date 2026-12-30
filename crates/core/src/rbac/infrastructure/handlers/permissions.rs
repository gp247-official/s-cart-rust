//! Permissions screen (US-RBAC-003): the list of permissions beside an edit panel whose `http_uri` is picked from
//! the admin paths the installed crates declared, with entries outside the picker kept as custom ones
//! (ADR-rbac-permission-route-picker), on the list/form protocol.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-permission-route-picker
// @aidlc-adr ADR-admin-shell-list-form-protocol

use laravel::auth::Authenticated;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;

use super::common::{
    ListState, StateView, columns, field_errors, list_pairs, resolve_state, search_texts, with_query,
    writing_administrator,
};
use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::application::translator::translator;
use crate::admin_shell::domain::list_query::{ListParams, ListQuery};
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::rbac::application::manage::{last_page, page_of};
use crate::rbac::application::permissions::{self, LIST, PermissionInput, PermissionRow};
use crate::rbac::application::route_picker::{PickerEntry, custom_entries, picker_entries};
use crate::rbac::domain::forms::{PERMISSION_NAME_MAX, SLUG_MAX};
use crate::rbac::domain::http_uri::MAX_ENTRIES;

/// List state and the permission being edited, from the query string.
#[laravel::query]
pub struct PermissionListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    edit: Option<i32>,
}

/// A permission as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct PermissionForm {
    #[serde(default)]
    #[validate(max_length(300))]
    name: String,
    #[serde(default)]
    #[validate(max_length(200))]
    slug: String,
    #[serde(default)]
    #[validate(max_items(400))]
    http_uri: Vec<String>,
    #[serde(default)]
    list: Option<ListState>,
    /// The administrator's own password: a permission decides what everybody who holds it may open.
    #[validate(required, current_password)]
    current_password: Password,
}

impl PermissionForm {
    /// The service input.
    fn input(&self) -> PermissionInput {
        PermissionInput {
            name: self.name.clone(),
            slug: self.slug.clone(),
            http_uri: self.http_uri.clone(),
        }
    }
}

/// Permissions to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct PermissionDeletion {
    #[validate(required, max_items(100))]
    ids: Vec<i32>,
    #[serde(default)]
    edit: Option<i32>,
    #[serde(default)]
    list: Option<ListState>,
}

/// The open permission with its entries split into picked and custom ones.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct EditingView {
    id: i32,
    name: String,
    slug: String,
    picked: Vec<String>,
    custom: Vec<String>,
}

/// The picker entries of the installed crates under the current admin prefix.
async fn offered() -> laravel::Result<Vec<PickerEntry>> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let config = laravel::config();
    let prefix = normalize_prefix(&config.section::<CoreConfig>().admin_prefix)
        .trim_matches('/')
        .to_string();
    Ok(picker_entries(registry.declared_routes(), &prefix))
}

/// Splits the stored entries of `row` into those the picker offers and custom ones.
fn editing_view(row: PermissionRow, offered: &[PickerEntry]) -> EditingView {
    let stored = row.http_uri.unwrap_or_default();
    let custom = custom_entries(&stored, offered);
    let picked = offered
        .iter()
        .filter(|offer| {
            stored
                .split(',')
                .any(|entry| entry.trim().eq_ignore_ascii_case(&offer.value))
        })
        .map(|offer| offer.value.clone())
        .collect();
    EditingView {
        id: row.id,
        name: row.name,
        slug: row.slug,
        picked,
        custom,
    }
}

/// The screen: a page of permissions and the edit panel when `edit` names a permission.
///
/// # Errors
///
/// Database, registry or translation failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn index(Query(params): Query<PermissionListQuery>) -> laravel::Result<Page> {
    let query = LIST.resolve(&ListParams {
        q: params.q.as_deref(),
        sort: params.sort.as_deref(),
        dir: params.dir.as_deref(),
        page: params.page,
        per_page: params.per_page,
    });
    let labels = translator().await?;
    let rows = permissions::list(&query).await?.with_query_string();
    let offered = offered().await?;
    let editing = match params.edit {
        Some(id) => permissions::find(id).await?.map(|row| editing_view(row, &offered)),
        None => None,
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "core::rbac/Permissions",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit.is_some() && editing.is_none(),
            "editing" => editing,
            "routes" => offered,
            "limits" => props! { "name" => PERMISSION_NAME_MAX, "slug" => SLUG_MAX, "entries" => MAX_ENTRIES },
        },
    ))
}

/// Adds a permission and opens it on the list page that holds it.
///
/// # Errors
///
/// A missing or wrong password on `current_password`; field errors; database failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<PermissionForm>,
) -> laravel::Result<Redirect> {
    writing_administrator(&user).await?;
    let labels = translator().await?;
    let id = match permissions::create(&form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    redirect_to_record(resolve_state(&LIST, form.list.as_ref()), id).await
}

/// Saves permission `id`; the list stays on its page.
///
/// # Errors
///
/// `404` for an unknown permission; a missing or wrong password on `current_password`; field errors; database failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn update(
    Params(id): Params<i32>,
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<PermissionForm>,
) -> laravel::Result<Redirect> {
    writing_administrator(&user).await?;
    let labels = translator().await?;
    if let Err(problems) = permissions::update(id, &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    redirect_to_record(resolve_state(&LIST, form.list.as_ref()), id).await
}

/// Deletes the selected permissions and their grants.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn destroy(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<PermissionDeletion>,
) -> laravel::Result<Redirect> {
    writing_administrator(&user).await?;
    let labels = translator().await?;
    if form.ids.is_empty() {
        invalid!(ids => labels.get("admin.not_empty", &[]));
    }
    let deleted = permissions::delete(&form.ids).await?;
    let message = if form.ids.len() > 1 {
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())])
    } else {
        labels.get("action.delete_success", &[])
    };
    inertia::flash(STATUS_FLASH, message)?;
    let mut query = resolve_state(&LIST, form.list.as_ref());
    query.page = query.page.min(last_page(permissions::count(&query).await?, &query));
    let edit = match form.edit.filter(|id| !form.ids.contains(id)) {
        Some(id) => permissions::find(id).await?.map(|_| id.to_string()),
        None => None,
    };
    Ok(Redirect::to(with_query(&route!(index)?, &list_pairs(&query, edit))))
}

/// Redirects to the list page holding permission `id`, with it open.
async fn redirect_to_record(mut query: ListQuery, id: i32) -> laravel::Result<Redirect> {
    let page = match page_of(&permissions::listed_ids(&query).await?, &query, &id) {
        Some(page) => page,
        None => {
            query.keyword = None;
            page_of(&permissions::listed_ids(&query).await?, &query, &id).unwrap_or(1)
        }
    };
    query.page = page;
    Ok(Redirect::to(with_query(
        &route!(index)?,
        &list_pairs(&query, Some(id.to_string())),
    )))
}
