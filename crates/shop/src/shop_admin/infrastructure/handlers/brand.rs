//! Brands screen (`shop::catalog/Brands`, US-SADM-002): the list beside a panel to add a brand or edit the open one.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, StateView, columns, search_texts};
use gp247_front::seo::infrastructure::panel::SeoPanelForm;
use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::common::{
    CatalogDeletion, CatalogListQuery, create_context, field_errors, last_page, list_url, owner_context, page_holding,
    posted_list, store_choices, store_filter,
};
use crate::shop_admin::application::brand::{self, BrandInput, IMAGE_MAX, LIST, NAME_MAX, URL_MAX};
use crate::shop_admin::domain::text::ALIAS_LIMIT;

/// A brand as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct BrandForm {
    #[serde(default)]
    #[validate(max_length(500))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(500))]
    alias: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    image: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    url: Option<String>,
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
    #[serde(default)]
    seo: Option<SeoPanelForm>,
}

impl BrandForm {
    /// The service input.
    fn input(&self) -> BrandInput {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        BrandInput {
            name: text(&self.name),
            alias: text(&self.alias),
            image: text(&self.image),
            url: text(&self.url),
            sort: text(&self.sort),
            status: text(&self.status),
            seo: self.seo.as_ref().map(SeoPanelForm::input),
        }
    }
}

/// The screen: a page of brands and the edit panel when `edit` names one.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub async fn index(Query(params): Query<CatalogListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = params.resolve(&LIST);
    let filter = store_filter(&scope);
    let labels = translator().await?;
    let rows = brand::list(&query, &filter).await?.with_query_string();
    let editing = match params.edit() {
        Some(id) => brand::find(id, &filter).await?,
        None => None,
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "shop::catalog/Brands",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "seo" => crate::seo::hooks::panel("brand", editing.as_ref().map(|brand| brand.id.as_str())).await?,
            "languages" => crate::shop_admin::application::records::active_languages().await?,
            "editing" => editing,
            "stores" => store_choices(&scope).await?,
            "limits" => props! { "name" => NAME_MAX, "alias" => ALIAS_LIMIT, "url" => URL_MAX, "image" => IMAGE_MAX },
        },
    ))
}

/// Adds a brand and opens it on the list page that holds it.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<BrandForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let context = create_context(&user, &scope, form.store_id.as_deref(), &labels).await?;
    let id = match brand::save(&context, None, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    back_to(&scope, form.list.as_ref(), id).await
}

/// Saves brand `id`; the list stays on the brand's page.
///
/// # Errors
///
/// `404` for a brand outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub async fn update(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<BrandForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(current) = brand::find(&id, &store_filter(&scope)).await? else {
        return Err(laravel::abort(404));
    };
    let context = owner_context(&user, &scope, &current.store_id);
    if let Err(problems) = brand::save(&context, Some(&id), &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    back_to(&scope, form.list.as_ref(), id).await
}

/// Deletes the selected brands the administrator may touch.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub async fn destroy(scope: AdminStore, Valid(form): Valid<CatalogDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let filter = store_filter(&scope);
    let deleted = brand::delete(&form.ids, &filter).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let mut query = posted_list(&LIST, form.list.as_ref());
    query.page = query.page.min(last_page(brand::count(&query, &filter).await?, &query));
    let edit = match form.edit.filter(|id| !form.ids.contains(id)) {
        Some(id) => brand::find(&id, &filter).await?.map(|row| row.id),
        None => None,
    };
    Ok(Redirect::to(list_url(&route!(index)?, &query, edit)))
}

/// Redirects to the list page holding brand `id`, with the brand open.
async fn back_to(scope: &AdminStore, state: Option<&ListState>, id: String) -> laravel::Result<Redirect> {
    let filter = store_filter(scope);
    let mut query = posted_list(&LIST, state);
    let mut ids = brand::listed_ids(&query, &filter).await?;
    if !ids.contains(&id) {
        query.keyword = None;
        ids = brand::listed_ids(&query, &filter).await?;
    }
    query.page = page_holding(&ids, &query, &id);
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id))))
}
