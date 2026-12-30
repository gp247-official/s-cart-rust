//! Links screen (`front::link/Index`, US-FADM-003): the list beside a panel to add a link or collection or edit the
//! open one. Link groups and collections offered are those of the link's store.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-003
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-store-content-assignment

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, StateView, columns, search_texts};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::common::{
    ContentDeletion, ContentListQuery, creation_store, field_errors, last_page, list_url, owner_store, page_holding,
    panel_store, posted_list, store_choices, store_filter,
};
use crate::front_admin::application::code_groups::{self, LINK_GROUPS};
use crate::front_admin::application::links::{self, LIST, LinkInput, NAME_MAX, URL_MAX};
use crate::front_admin::domain::problems::TARGETS;

/// A link as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct LinkForm {
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default, rename = "type")]
    #[validate(max_length(20))]
    kind: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    url: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    target: Option<String>,
    #[serde(default)]
    #[validate(max_length(100))]
    collection_id: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    group: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    sort: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
}

impl LinkForm {
    /// The service input.
    fn input(&self) -> LinkInput {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        LinkInput {
            name: text(&self.name),
            kind: text(&self.kind),
            url: text(&self.url),
            target: text(&self.target),
            collection_id: text(&self.collection_id),
            group: text(&self.group),
            sort: text(&self.sort),
            status: text(&self.status),
        }
    }
}

/// The screen: a page of links and the edit panel when `edit` names one.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit front-admin · story US-FADM-003
pub async fn index(Query(params): Query<ContentListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = params.resolve(&LIST);
    let filter = store_filter(&scope);
    let labels = translator().await?;
    let rows = links::list(&query, &filter).await?.with_query_string();
    let editing = match params.edit() {
        Some(id) => links::find(id, &filter).await?,
        None => None,
    };
    let store = panel_store(&scope, editing.as_ref().map(|row| row.store_id.as_str()));
    let (groups, collections) = match &store {
        Some(store) => (
            code_groups::choices(&LINK_GROUPS, store).await?,
            links::collections(store, editing.as_ref().map(|row| row.id.as_str())).await?,
        ),
        None => (Vec::new(), Vec::new()),
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "front::link/Index",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "editing" => editing,
            "stores" => store_choices(&scope).await?,
            "groups" => groups,
            "collections" => collections,
            "targets" => TARGETS,
            "limits" => props! { "name" => NAME_MAX, "url" => URL_MAX },
        },
    ))
}

/// Adds a link of the administrator's store and opens it.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-store-content-assignment
pub async fn store(scope: AdminStore, Valid(form): Valid<LinkForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let store = creation_store(&scope, form.store_id.as_deref(), &labels).await?;
    let id = match links::create(&store, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    back_to(&scope, form.list.as_ref(), id).await
}

/// Saves link `id`; the list stays on its page.
///
/// # Errors
///
/// `404` for a link outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update(
    Params(id): Params<String>,
    scope: AdminStore,
    Valid(form): Valid<LinkForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(current) = links::find(&id, &store_filter(&scope)).await? else {
        return Err(laravel::abort(404));
    };
    let store = owner_store(&current.store_id)?;
    if let Err(problems) = links::update(&current, &store, &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    back_to(&scope, form.list.as_ref(), current.id).await
}

/// Deletes the selected links the administrator may touch.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit front-admin · story US-FADM-003
pub async fn destroy(scope: AdminStore, Valid(form): Valid<ContentDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let filter = store_filter(&scope);
    let deleted = links::delete(&form.ids, &filter).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let mut query = posted_list(&LIST, form.list.as_ref());
    query.page = query.page.min(last_page(links::count(&query, &filter).await?, &query));
    let edit = match form.edit.clone().filter(|id| !form.ids.contains(id)) {
        Some(id) => links::find(&id, &filter).await?.map(|row| row.id),
        None => None,
    };
    Ok(Redirect::to(list_url(&route!(index)?, &query, edit)))
}

/// Redirects to the list page holding link `id`, with the link open.
async fn back_to(scope: &AdminStore, state: Option<&ListState>, id: String) -> laravel::Result<Redirect> {
    let filter = store_filter(scope);
    let mut query = posted_list(&LIST, state);
    let mut ids = links::listed_ids(&query, &filter).await?;
    if !ids.contains(&id) {
        query.keyword = None;
        ids = links::listed_ids(&query, &filter).await?;
    }
    query.page = page_holding(&ids, &query, &id);
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id))))
}
