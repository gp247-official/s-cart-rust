//! Administrators screen (US-RBAC-003): the list of administrator accounts beside an edit panel with the
//! account's details, password, status, roles and direct permissions, on the list/form protocol.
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
use crate::admin_shell::domain::admin_account::{EMAIL_MAX, USERNAME_MAX};
use crate::admin_shell::domain::list_query::{ListParams, ListQuery};
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::rbac::application::admin_users::{self, LIST, UserInput};
use crate::rbac::application::manage::{last_page, page_of, permission_choices, role_choices};
use crate::rbac::domain::forms::USER_NAME_MAX;

/// List state and the account being edited, from the query string.
#[laravel::query]
pub struct UserListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    edit: Option<String>,
}

/// An account as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct UserForm {
    #[serde(default)]
    #[validate(max_length(200))]
    username: String,
    #[serde(default)]
    #[validate(max_length(300))]
    name: String,
    #[serde(default)]
    #[validate(max_length(300))]
    email: String,
    #[serde(default)]
    password: Option<Password>,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    #[validate(max_items(1000))]
    role_ids: Vec<i32>,
    #[serde(default)]
    #[validate(max_items(1000))]
    permission_ids: Vec<i32>,
    #[serde(default)]
    list: Option<ListState>,
    // WHY asked again: whoever adds an administrator or sets somebody's password gets a way in that outlives the session, so
    // an open session alone must not be enough. The routes limit the guesses.
    #[validate(required, current_password)]
    current_password: Password,
}

impl UserForm {
    /// The service input; an empty password means "keep the current one".
    fn input(&self) -> UserInput {
        UserInput {
            username: self.username.clone(),
            name: self.name.clone(),
            email: self.email.clone(),
            password: self.password.clone().filter(|password| !password.as_str().is_empty()),
            active: self.active,
            role_ids: self.role_ids.clone(),
            permission_ids: self.permission_ids.clone(),
        }
    }
}

/// Accounts to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct UserDeletion {
    #[validate(required, max_items(100))]
    ids: Vec<String>,
    #[serde(default)]
    edit: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
}

/// The screen: a page of accounts and the edit panel when `edit` names one.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn index(
    Query(params): Query<UserListQuery>,
    Authenticated(user): Authenticated<AdminUser>,
) -> laravel::Result<Page> {
    let query = LIST.resolve(&ListParams {
        q: params.q.as_deref(),
        sort: params.sort.as_deref(),
        dir: params.dir.as_deref(),
        page: params.page,
        per_page: params.per_page,
    });
    let labels = translator().await?;
    let rows = admin_users::list(&query).await?.with_query_string();
    let editing = match params.edit.as_deref() {
        Some(id) => admin_users::find(id).await?,
        None => None,
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "core::rbac/Users",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit.is_some() && editing.is_none(),
            "editing" => editing,
            "self" => user.id,
            "roles" => role_choices().await?,
            "permissions" => permission_choices().await?,
            "limits" => props! { "username" => USERNAME_MAX, "name" => USER_NAME_MAX, "email" => EMAIL_MAX },
        },
    ))
}

/// Adds an account, once the administrator typed their own password again, and opens it on the list page that holds it.
///
/// # Errors
///
/// A wrong password on `current_password`; field errors and guard refusals; database failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<UserForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let actor = writing_administrator(&user).await?;
    let id = match admin_users::create(&actor, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    redirect_to_record(resolve_state(&LIST, form.list.as_ref()), id).await
}

/// Saves account `id`, once the administrator typed their own password again; the list stays on its page.
///
/// # Errors
///
/// `404` for an unknown account; a wrong password on `current_password`; field errors and guard refusals; database failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn update(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<UserForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let actor = writing_administrator(&user).await?;
    if let Err(problems) = admin_users::update(&actor, &id, &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    redirect_to_record(resolve_state(&LIST, form.list.as_ref()), id).await
}

/// Deletes the selected accounts; one guard refusal keeps them all.
///
/// # Errors
///
/// A guard refusal (as an `ids` error); database failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn destroy(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<UserDeletion>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let actor = writing_administrator(&user).await?;
    let deleted = match admin_users::delete(&actor, &form.ids).await? {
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
    query.page = query.page.min(last_page(admin_users::count(&query).await?, &query));
    let edit = match form.edit.filter(|id| !form.ids.contains(id)) {
        Some(id) => admin_users::find(&id).await?.map(|_| id),
        None => None,
    };
    Ok(Redirect::to(with_query(&route!(index)?, &list_pairs(&query, edit))))
}

/// Redirects to the list page holding account `id`, with it open.
async fn redirect_to_record(mut query: ListQuery, id: String) -> laravel::Result<Redirect> {
    let page = match page_of(&admin_users::listed_ids(&query).await?, &query, &id) {
        Some(page) => page,
        None => {
            query.keyword = None;
            page_of(&admin_users::listed_ids(&query).await?, &query, &id).unwrap_or(1)
        }
    };
    query.page = page;
    Ok(Redirect::to(with_query(&route!(index)?, &list_pairs(&query, Some(id)))))
}
