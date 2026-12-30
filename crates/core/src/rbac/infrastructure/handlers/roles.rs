//! Roles screen (US-RBAC-003): the list of roles beside an edit panel with the role's permissions and
//! administrators, on the list/form protocol (ADR-admin-shell-list-form-protocol).
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-permission-route-picker
// @aidlc-adr ADR-admin-shell-list-form-protocol

use laravel::auth::Authenticated;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use super::common::{
    ListState, StateView, columns, field_errors, guard_message, list_pairs, resolve_state, search_texts, with_query,
    writing_administrator,
};
use crate::admin_shell::application::translator::translator;
use crate::admin_shell::domain::list_query::{ListParams, ListQuery};
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::rbac::application::manage::{last_page, page_of, permission_choices, user_choices};
use crate::rbac::application::roles::{self, LIST, RoleInput};
use crate::rbac::domain::forms::{ROLE_NAME_MAX, SLUG_MAX};

/// List state and the role being edited, from the query string.
#[laravel::query]
pub struct RoleListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    edit: Option<i32>,
}

/// A role as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct RoleForm {
    #[serde(default)]
    #[validate(max_length(200))]
    name: String,
    #[serde(default)]
    #[validate(max_length(200))]
    slug: String,
    #[serde(default)]
    #[validate(max_items(1000))]
    permission_ids: Vec<i32>,
    #[serde(default)]
    #[validate(max_items(1000))]
    user_ids: Vec<String>,
    #[serde(default)]
    list: Option<ListState>,
    /// The administrator's own password: a role decides who may do what.
    #[validate(required, current_password)]
    current_password: Password,
}

impl RoleForm {
    /// The service input.
    fn input(&self) -> RoleInput {
        RoleInput {
            name: self.name.clone(),
            slug: self.slug.clone(),
            permission_ids: self.permission_ids.clone(),
            user_ids: self.user_ids.clone(),
        }
    }
}

/// Roles to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct RoleDeletion {
    #[validate(required, max_items(100))]
    ids: Vec<i32>,
    #[serde(default)]
    edit: Option<i32>,
    #[serde(default)]
    list: Option<ListState>,
}

/// The screen: a page of roles and the edit panel when `edit` names a role.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn index(Query(params): Query<RoleListQuery>) -> laravel::Result<Page> {
    let query = LIST.resolve(&ListParams {
        q: params.q.as_deref(),
        sort: params.sort.as_deref(),
        dir: params.dir.as_deref(),
        page: params.page,
        per_page: params.per_page,
    });
    let labels = translator().await?;
    let rows = roles::list(&query).await?.with_query_string();
    let editing = match params.edit {
        Some(id) => roles::find(id).await?,
        None => None,
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "core::rbac/Roles",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit.is_some() && editing.is_none(),
            "editing" => editing,
            "permissions" => permission_choices().await?,
            "users" => user_choices().await?,
            "limits" => props! { "name" => ROLE_NAME_MAX, "slug" => SLUG_MAX },
        },
    ))
}

/// Adds a role and opens it on the list page that holds it.
///
/// # Errors
///
/// A missing or wrong password on `current_password`; field errors and guard refusals; database failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<RoleForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let actor = writing_administrator(&user).await?;
    let id = match roles::create(&actor, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    redirect_to_record(resolve_state(&LIST, form.list.as_ref()), id).await
}

/// Saves role `id`; the list stays on the role's page.
///
/// # Errors
///
/// `404` for an unknown role; a missing or wrong password on `current_password`; field errors and guard refusals; database
/// failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn update(
    Params(id): Params<i32>,
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<RoleForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let actor = writing_administrator(&user).await?;
    if let Err(problems) = roles::update(&actor, id, &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    redirect_to_record(resolve_state(&LIST, form.list.as_ref()), id).await
}

/// Deletes the selected roles; a built-in role refuses the whole deletion.
///
/// # Errors
///
/// A guard refusal (as an `ids` error); database failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn destroy(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<RoleDeletion>,
) -> laravel::Result<Redirect> {
    writing_administrator(&user).await?;
    let labels = translator().await?;
    let deleted = match roles::delete(&form.ids).await? {
        Ok(deleted) => deleted,
        Err(error) => invalid!(ids => guard_message(error, &labels)),
    };
    let message = if form.ids.len() > 1 {
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())])
    } else {
        labels.get("action.delete_success", &[])
    };
    inertia::flash(STATUS_FLASH, message)?;
    let mut query = resolve_state(&LIST, form.list.as_ref());
    query.page = query.page.min(last_page_of(&query).await?);
    let edit = match form.edit.filter(|id| !form.ids.contains(id)) {
        Some(id) => roles::find(id).await?.map(|_| id.to_string()),
        None => None,
    };
    Ok(Redirect::to(with_query(&route!(index)?, &list_pairs(&query, edit))))
}

/// Last page of the list in state `query`.
async fn last_page_of(query: &ListQuery) -> laravel::Result<u64> {
    let rows = roles::count(query).await?;
    Ok(last_page(rows, query))
}

/// Redirects to the list page holding role `id`, with the role open; without the keyword when it hides the role.
async fn redirect_to_record(mut query: ListQuery, id: i32) -> laravel::Result<Redirect> {
    let page = match page_of(&roles::listed_ids(&query).await?, &query, &id) {
        Some(page) => page,
        None => {
            query.keyword = None;
            page_of(&roles::listed_ids(&query).await?, &query, &id).unwrap_or(1)
        }
    };
    query.page = page;
    Ok(Redirect::to(with_query(
        &route!(index)?,
        &list_pairs(&query, Some(id.to_string())),
    )))
}
