//! Pages screen (`front::page/Index`, US-FADM-002, US-FADM-page-duplicate): the list beside a panel to add a page
//! or edit the open one, with one tab per active language, and the duplicate action of a saved page.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-002
// @aidlc-story US-FADM-page-duplicate
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-store-content-assignment

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, StateView, columns, search_texts};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::common::{
    ContentDeletion, ContentListQuery, creation_store, field_errors, last_page, list_url, page_holding, panel_store,
    posted_list, store_choices, store_filter,
};
use crate::front_admin::application::media::{self, PAGE};
use crate::front_admin::application::page_duplicator::{self, DuplicateError};
use crate::front_admin::application::pages::{
    self, DESCRIPTION_MAX, Description, KEYWORD_MAX, LIST, PageInput, TITLE_MAX,
};
use crate::front_admin::application::records::active_languages;
use crate::front_admin::domain::text::ALIAS_LIMIT;
use crate::seo::application::content_meta;
use crate::seo::infrastructure::panel::SeoPanelForm;

/// One language of a page as the form posts it.
#[laravel::input]
pub struct DescriptionForm {
    #[validate(max_length(10))]
    lang: String,
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    keyword: Option<String>,
    #[serde(default)]
    #[validate(max_length(2000))]
    description: Option<String>,
    #[serde(default)]
    #[validate(max_length(5_000_000))]
    content: Option<String>,
}

/// A page as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct PageForm {
    #[serde(default)]
    #[validate(max_length(1000))]
    alias: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    image: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    #[serde(default)]
    #[validate(max_items(50))]
    descriptions: Vec<DescriptionForm>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
    #[serde(default)]
    seo: Option<SeoPanelForm>,
}

impl PageForm {
    /// The service input.
    fn input(&self) -> PageInput {
        PageInput {
            alias: self.alias.clone().unwrap_or_default(),
            image: self.image.clone().unwrap_or_default(),
            status: self.status.clone().unwrap_or_default(),
            descriptions: self
                .descriptions
                .iter()
                .map(|d| Description {
                    lang: d.lang.clone(),
                    name: d.name.clone(),
                    keyword: d.keyword.clone(),
                    description: d.description.clone(),
                    content: d.content.clone(),
                })
                .collect(),
            seo: self.seo.as_ref().map(SeoPanelForm::input),
        }
    }
}

/// The screen: a page of pages and the edit panel when `edit` names one.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit front-admin · story US-FADM-002
pub async fn index(Query(params): Query<ContentListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = params.resolve(&LIST);
    let filter = store_filter(&scope);
    let labels = translator().await?;
    let locale = current_locale();
    let rows = pages::list(&query, &filter, locale.as_str()).await?.with_query_string();
    let editing = match params.edit() {
        Some(id) => pages::find(id, &filter, locale.as_str()).await?,
        None => None,
    };
    let store = panel_store(&scope, editing.as_ref().map(|record| record.page.store_id.as_str()));
    let languages = active_languages().await?;
    let codes: Vec<String> = languages.iter().map(|language| language.code.clone()).collect();
    let seo = content_meta::panel("page", editing.as_ref().map(|record| record.page.id.as_str()), &codes).await?;
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "front::page/Index",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "editing" => editing,
            "stores" => store_choices(&scope).await?,
            "languages" => languages,
            "seo" => seo,
            "imageFolder" => store.map(|store| media::folder_hint(PAGE, &store)),
            "limits" => props! {
                "alias" => ALIAS_LIMIT, "title" => TITLE_MAX, "keyword" => KEYWORD_MAX, "description" => DESCRIPTION_MAX,
            },
        },
    ))
}

/// Adds a page of the administrator's store and opens it.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-store-content-assignment
pub async fn store(scope: AdminStore, Valid(form): Valid<PageForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let store = creation_store(&scope, form.store_id.as_deref(), &labels).await?;
    let languages = active_languages().await?;
    let id = match pages::create(&store, &form.input(), &languages).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    back_to(&scope, form.list.as_ref(), id).await
}

/// Saves page `id`; the list stays on its page.
///
/// # Errors
///
/// `404` for a page outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update(
    Params(id): Params<String>,
    scope: AdminStore,
    Valid(form): Valid<PageForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(current) = pages::find(&id, &store_filter(&scope), "").await? else {
        return Err(laravel::abort(404));
    };
    let languages = active_languages().await?;
    if let Err(problems) = pages::update(&current.page, &form.input(), &languages).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    back_to(&scope, form.list.as_ref(), current.page.id).await
}

/// List state posted with the duplicate button.
#[laravel::input]
#[validate(authenticated)]
pub struct DuplicateForm {
    #[serde(default)]
    list: Option<ListState>,
}

/// Duplicates the saved page `id` (not the form being typed) and opens the copy.
///
/// # Errors
///
/// `404` for a page outside the administrator's stores; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-page-duplicate
pub async fn duplicate(
    Params(id): Params<String>,
    scope: AdminStore,
    Valid(form): Valid<DuplicateForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(source) = pages::find(&id, &store_filter(&scope), "").await? else {
        return Err(laravel::abort(404));
    };
    let copy = match page_duplicator::duplicate(&source.page).await {
        Ok(copy) => copy,
        Err(DuplicateError::AliasExhausted) => {
            let mut errors = laravel::validation::InvalidInput::new();
            errors.add("alias", labels.get("admin.front_admin.rule.taken", &[]));
            return Err(errors.into());
        }
        Err(DuplicateError::Database(error)) => return Err(error),
    };
    inertia::flash(STATUS_FLASH, labels.get("admin.page.duplicate_success", &[]))?;
    back_to(&scope, form.list.as_ref(), copy).await
}

/// Deletes the selected pages the administrator may touch.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit front-admin · story US-FADM-002
pub async fn destroy(scope: AdminStore, Valid(form): Valid<ContentDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let filter = store_filter(&scope);
    let deleted = pages::delete(&form.ids, &filter).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let mut query = posted_list(&LIST, form.list.as_ref());
    query.page = query.page.min(last_page(pages::count(&query, &filter).await?, &query));
    let edit = match form.edit.clone().filter(|id| !form.ids.contains(id)) {
        Some(id) => pages::find(&id, &filter, "").await?.map(|record| record.page.id),
        None => None,
    };
    Ok(Redirect::to(list_url(&route!(index)?, &query, edit)))
}

/// Redirects to the list page holding page `id`, with the page open.
async fn back_to(scope: &AdminStore, state: Option<&ListState>, id: String) -> laravel::Result<Redirect> {
    let filter = store_filter(scope);
    let mut query = posted_list(&LIST, state);
    let mut ids = pages::listed_ids(&query, &filter).await?;
    if !ids.contains(&id) {
        query.keyword = None;
        ids = pages::listed_ids(&query, &filter).await?;
    }
    query.page = page_holding(&ids, &query, &id);
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id))))
}
