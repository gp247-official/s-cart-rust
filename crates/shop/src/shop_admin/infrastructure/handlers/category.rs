//! Categories screen (`shop::catalog/Categories`, US-SADM-002): the list beside a panel to add a category or edit the
//! open one, with a tab of texts per active language and the parent chosen among the store's categories.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

use gp247_front::seo::infrastructure::panel::SeoPanelForm;
use std::collections::BTreeMap;

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, StateView, columns, search_texts};
use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::common::{
    CatalogDeletion, CatalogListQuery, create_context, field_errors, last_page, list_url, owner_context, page_holding,
    posted_list, store_choices, store_filter,
};
use crate::shop_admin::application::category::{
    self, CategoryInput, CategoryText, DESCRIPTION_MAX, IMAGE_MAX, KEYWORD_MAX, LIST, NAME_MAX,
};
use crate::shop_admin::application::records::active_languages;
use crate::shop_admin::domain::text::ALIAS_LIMIT;

/// Texts of a category in one language, as posted.
#[laravel::input]
pub struct CategoryTextForm {
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    keyword: Option<String>,
    #[serde(default)]
    #[validate(max_length(2000))]
    description: Option<String>,
}

/// A category as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct CategoryForm {
    #[serde(default)]
    #[validate(max_length(500))]
    alias: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    image: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    parent: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    top: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    sort: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
    #[serde(default)]
    #[validate(max_items(20))]
    descriptions: BTreeMap<String, CategoryTextForm>,
    #[serde(default)]
    list: Option<ListState>,
    #[serde(default)]
    seo: Option<SeoPanelForm>,
}

impl CategoryForm {
    /// The service input.
    fn input(&self) -> CategoryInput {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        CategoryInput {
            alias: text(&self.alias),
            image: text(&self.image),
            parent: text(&self.parent),
            top: text(&self.top),
            status: text(&self.status),
            sort: text(&self.sort),
            descriptions: self
                .descriptions
                .iter()
                .map(|(lang, form)| {
                    (
                        lang.clone(),
                        CategoryText {
                            lang: lang.clone(),
                            name: text(&form.name),
                            keyword: text(&form.keyword),
                            description: text(&form.description),
                        },
                    )
                })
                .collect(),
            seo: self.seo.as_ref().map(SeoPanelForm::input),
        }
    }
}

/// The screen: a page of categories and the edit panel when `edit` names one.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub async fn index(Query(params): Query<CatalogListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = params.resolve(&LIST);
    let filter = store_filter(&scope);
    let locale = current_locale();
    let labels = translator().await?;
    let rows = category::list(&query, &filter, locale.as_str())
        .await?
        .with_query_string();
    let editing = match params.edit() {
        Some(id) => category::find(id, &filter, locale.as_str()).await?,
        None => None,
    };
    let stores = store_choices(&scope).await?;
    // WHY: a root administrator adding a category to another store picks its parent among that store's categories.
    let parent_store = match &editing {
        Some(detail) => Some(detail.row.store_id.clone()),
        None if stores.is_some() => None,
        None => Some(scope.store().as_str().to_string()),
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "shop::catalog/Categories",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "seo" => crate::seo::hooks::panel("category", editing.as_ref().map(|detail| detail.row.id.as_str())).await?,
            "editing" => editing,
            "stores" => stores,
            "languages" => active_languages().await?,
            "parents" => category::choices(parent_store.as_deref(), locale.as_str()).await?,
            "limits" => props! {
                "name" => NAME_MAX, "keyword" => KEYWORD_MAX, "description" => DESCRIPTION_MAX,
                "alias" => ALIAS_LIMIT, "image" => IMAGE_MAX,
            },
        },
    ))
}

/// Adds a category and opens it on the list page that holds it.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<CategoryForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let context = create_context(&user, &scope, form.store_id.as_deref(), &labels).await?;
    let id = match category::save(&context, None, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    back_to(&scope, form.list.as_ref(), id).await
}

/// Saves category `id`; the list stays on its page.
///
/// # Errors
///
/// `404` for a category outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub async fn update(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<CategoryForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(current) = category::find(&id, &store_filter(&scope), "").await? else {
        return Err(laravel::abort(404));
    };
    let context = owner_context(&user, &scope, &current.row.store_id);
    if let Err(problems) = category::save(&context, Some(&id), &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    back_to(&scope, form.list.as_ref(), id).await
}

/// Deletes the selected categories the administrator may touch.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub async fn destroy(scope: AdminStore, Valid(form): Valid<CatalogDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let filter = store_filter(&scope);
    let deleted = category::delete(&form.ids, &filter).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let mut query = posted_list(&LIST, form.list.as_ref());
    query.page = query
        .page
        .min(last_page(category::count(&query, &filter).await?, &query));
    let edit = match form.edit.filter(|id| !form.ids.contains(id)) {
        Some(id) => category::find(&id, &filter, "").await?.map(|detail| detail.row.id),
        None => None,
    };
    Ok(Redirect::to(list_url(&route!(index)?, &query, edit)))
}

/// Redirects to the list page holding category `id`, with the category open.
async fn back_to(scope: &AdminStore, state: Option<&ListState>, id: String) -> laravel::Result<Redirect> {
    let filter = store_filter(scope);
    let locale = current_locale();
    let mut query = posted_list(&LIST, state);
    let mut ids = category::listed_ids(&query, &filter, locale.as_str()).await?;
    if !ids.contains(&id) {
        query.keyword = None;
        ids = category::listed_ids(&query, &filter, locale.as_str()).await?;
    }
    query.page = page_holding(&ids, &query, &id);
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id))))
}
