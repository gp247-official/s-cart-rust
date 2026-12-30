//! Product tags screen (`shop::catalog/ProductTags`, US-SADM-product-tag-manager): the site-wide tags with the
//! number of products using each; an administrator of the root store adds, edits and deletes them.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-tag-manager
// @aidlc-adr ADR-shop-admin-catalog-screen-composition
// @aidlc-adr ADR-shop-admin-catalog-store-integrity

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, StateView, columns, search_texts};
use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use super::common::{
    CatalogDeletion, CatalogListQuery, field_errors, last_page, list_url, page_holding, posted_list, rule_message,
};
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::application::product_tag::{self, ALIAS_MAX, LIST, NAME_MAX, TagInput};

/// A tag as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct TagForm {
    #[serde(default)]
    #[validate(max_length(500))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(500))]
    alias: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    sort: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
}

impl TagForm {
    /// The service input.
    fn input(&self) -> TagInput {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        TagInput {
            name: text(&self.name),
            alias: text(&self.alias),
            sort: text(&self.sort),
            status: text(&self.status),
        }
    }
}

/// Write context of `user`: tags are site-wide, so only the root store's administrators may change them.
fn context(user: &AdminUser, scope: &AdminStore) -> WriteContext {
    WriteContext::admin(scope.store().clone(), user.id.clone(), scope.is_root())
}

/// The screen: a page of tags and the edit panel when `edit` names one.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tag-manager
pub async fn index(Query(params): Query<CatalogListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = params.resolve(&LIST);
    let labels = translator().await?;
    let rows = product_tag::list(&query).await?.with_query_string();
    let editing = match params.edit() {
        Some(id) => product_tag::find(id).await?,
        None => None,
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "shop::catalog/ProductTags",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "editing" => editing,
            "stores" => Option::<Vec<String>>::None,
            "rootOnly" => !scope.is_root(),
            "limits" => props! { "name" => NAME_MAX, "alias" => ALIAS_MAX },
        },
    ))
}

/// Adds a tag and opens it on the list page that holds it.
///
/// # Errors
///
/// Field errors (including a store administrator's refusal); database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tag-manager
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<TagForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let id = match product_tag::save(&context(&user, &scope), None, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    back_to(form.list.as_ref(), id).await
}

/// Saves tag `id`; the list stays on its page.
///
/// # Errors
///
/// `404` for an unknown tag; field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tag-manager
pub async fn update(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<TagForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    if product_tag::find(&id).await?.is_none() {
        return Err(laravel::abort(404));
    }
    if let Err(problems) = product_tag::save(&context(&user, &scope), Some(&id), &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    back_to(form.list.as_ref(), id).await
}

/// Deletes the selected tags and takes them off every product.
///
/// # Errors
///
/// An `ids` error for a store administrator; database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tag-manager
pub async fn destroy(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<CatalogDeletion>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let deleted = match product_tag::delete(&context(&user, &scope), &form.ids).await? {
        Ok(deleted) => deleted,
        Err(problem) => invalid!(ids => rule_message(&problem.rule, &labels)),
    };
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let mut query = posted_list(&LIST, form.list.as_ref());
    query.page = query.page.min(last_page(product_tag::count(&query).await?, &query));
    let edit = match form.edit.filter(|id| !form.ids.contains(id)) {
        Some(id) => product_tag::find(&id).await?.map(|row| row.id),
        None => None,
    };
    Ok(Redirect::to(list_url(&route!(index)?, &query, edit)))
}

/// Redirects to the list page holding tag `id`, with the tag open.
async fn back_to(state: Option<&ListState>, id: String) -> laravel::Result<Redirect> {
    let mut query = posted_list(&LIST, state);
    let mut ids = product_tag::listed_ids(&query).await?;
    if !ids.contains(&id) {
        query.keyword = None;
        ids = product_tag::listed_ids(&query).await?;
    }
    query.page = page_holding(&ids, &query, &id);
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id))))
}
