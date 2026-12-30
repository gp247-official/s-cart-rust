//! Banners screen (`front::banner/Index`, US-FADM-001): the list beside a panel to add a banner or edit the open
//! one. Banner types and the image folder offered are those of the banner's store.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-001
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
use crate::front_admin::application::banners::{self, BannerInput, LIST, NAME_MAX, URL_MAX};
use crate::front_admin::application::code_groups::{self, BANNER_TYPES};
use crate::front_admin::application::media::{self, BANNER};
use crate::front_admin::domain::problems::TARGETS;

/// A banner as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct BannerForm {
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    image: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    url: Option<String>,
    #[serde(default, rename = "type")]
    #[validate(max_length(200))]
    kind: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    target: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    sort: Option<String>,
    #[serde(default)]
    #[validate(max_length(1_000_000))]
    html: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
}

impl BannerForm {
    /// The service input.
    fn input(&self) -> BannerInput {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        BannerInput {
            name: text(&self.name),
            image: text(&self.image),
            url: text(&self.url),
            kind: text(&self.kind),
            target: text(&self.target),
            sort: text(&self.sort),
            html: text(&self.html),
            status: text(&self.status),
        }
    }
}

/// The screen: a page of banners and the edit panel when `edit` names one.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit front-admin · story US-FADM-001
pub async fn index(Query(params): Query<ContentListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = params.resolve(&LIST);
    let filter = store_filter(&scope);
    let labels = translator().await?;
    let rows = banners::list(&query, &filter).await?.with_query_string();
    let editing = match params.edit() {
        Some(id) => banners::find(id, &filter).await?,
        None => None,
    };
    let store = panel_store(&scope, editing.as_ref().map(|row| row.store_id.as_str()));
    let types = match &store {
        Some(store) => code_groups::choices(&BANNER_TYPES, store).await?,
        None => Vec::new(),
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "front::banner/Index",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "editing" => editing,
            "stores" => store_choices(&scope).await?,
            "types" => types,
            "targets" => TARGETS,
            "imageFolder" => store.map(|store| media::folder_hint(BANNER, &store)),
            "limits" => props! { "name" => NAME_MAX, "url" => URL_MAX },
        },
    ))
}

/// Adds a banner of the administrator's store and opens it.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-store-content-assignment
pub async fn store(scope: AdminStore, Valid(form): Valid<BannerForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let store = creation_store(&scope, form.store_id.as_deref(), &labels).await?;
    let id = match banners::create(&store, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    back_to(&scope, form.list.as_ref(), id).await
}

/// Saves banner `id`; the list stays on its page.
///
/// # Errors
///
/// `404` for a banner outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update(
    Params(id): Params<String>,
    scope: AdminStore,
    Valid(form): Valid<BannerForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(current) = banners::find(&id, &store_filter(&scope)).await? else {
        return Err(laravel::abort(404));
    };
    let store = owner_store(&current.store_id)?;
    if let Err(problems) = banners::update(&current, &store, &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    back_to(&scope, form.list.as_ref(), current.id).await
}

/// Deletes the selected banners the administrator may touch.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit front-admin · story US-FADM-001
pub async fn destroy(scope: AdminStore, Valid(form): Valid<ContentDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let filter = store_filter(&scope);
    let deleted = banners::delete(&form.ids, &filter).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let mut query = posted_list(&LIST, form.list.as_ref());
    query.page = query
        .page
        .min(last_page(banners::count(&query, &filter).await?, &query));
    let edit = match form.edit.clone().filter(|id| !form.ids.contains(id)) {
        Some(id) => banners::find(&id, &filter).await?.map(|row| row.id),
        None => None,
    };
    Ok(Redirect::to(list_url(&route!(index)?, &query, edit)))
}

/// Redirects to the list page holding banner `id`, with the banner open.
async fn back_to(scope: &AdminStore, state: Option<&ListState>, id: String) -> laravel::Result<Redirect> {
    let filter = store_filter(scope);
    let mut query = posted_list(&LIST, state);
    let mut ids = banners::listed_ids(&query, &filter).await?;
    if !ids.contains(&id) {
        query.keyword = None;
        ids = banners::listed_ids(&query, &filter).await?;
    }
    query.page = page_holding(&ids, &query, &id);
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id))))
}
