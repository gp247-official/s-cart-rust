//! Tax screen (`shop::setting/Taxes`, path `tax` as in S-Cart PHP): the taxes of the administrator's stores beside a
//! panel to add or edit one; a tax still in use cannot be deleted.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-customers-config-php-deviations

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
    CatalogListQuery, create_context, field_errors, list_url, owner_context, posted_list, rule_message, store_choices,
    store_filter,
};
use crate::shop_admin::application::tax::{self, LIST};
use crate::shop_admin::domain::tax_rules::{NAME_MAX, RATE_MAX, TaxInput};

/// A tax as the panel posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct TaxForm {
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(40))]
    value: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
}

impl TaxForm {
    /// The service input.
    fn input(&self) -> TaxInput {
        TaxInput {
            name: self.name.clone().unwrap_or_default(),
            value: self.value.clone().unwrap_or_default(),
        }
    }
}

/// Taxes to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct TaxDeletion {
    #[validate(required, max_items(100))]
    ids: Vec<i32>,
    /// Record open in the panel (posted by the list, unused here).
    #[serde(default)]
    #[allow(
        dead_code,
        reason = "the shared list posts it; these screens reopen nothing after a delete"
    )]
    edit: Option<i32>,
    #[serde(default)]
    list: Option<ListState>,
}

/// The screen.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub async fn index(Query(params): Query<CatalogListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = params.resolve(&LIST);
    let filter = store_filter(&scope);
    let labels = translator().await?;
    let rows = tax::list(&query, &filter).await?.with_query_string();
    let editing = match params.edit().and_then(|id| id.parse::<i32>().ok()) {
        Some(id) => tax::find(id, &filter).await?,
        None => None,
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "shop::setting/Taxes",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "editing" => editing,
            "stores" => store_choices(&scope).await?,
            "limits" => props! { "name" => NAME_MAX, "value" => RATE_MAX },
        },
    ))
}

/// Adds a tax to the administrator's store (or the store the root administrator chose) and opens it.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<TaxForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let context = create_context(&user, &scope, form.store_id.as_deref(), &labels).await?;
    let id = match tax::save(&context, None, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    let query = posted_list(&LIST, form.list.as_ref());
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id.to_string()))))
}

/// Saves tax `id`.
///
/// # Errors
///
/// `404` for a tax outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub async fn update(
    Params(id): Params<i32>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<TaxForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(current) = tax::find(id, &store_filter(&scope)).await? else {
        return Err(laravel::abort(404));
    };
    let context = owner_context(&user, &scope, &current.store_id);
    if let Err(problems) = tax::save(&context, Some(id), &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    let query = posted_list(&LIST, form.list.as_ref());
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id.to_string()))))
}

/// Deletes the selected taxes the administrator may touch, or none when one is still in use.
///
/// # Errors
///
/// An error on `ids` naming the tax in use; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub async fn destroy(scope: AdminStore, Valid(form): Valid<TaxDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let deleted = match tax::delete(&form.ids, &store_filter(&scope)).await? {
        Ok(deleted) => deleted,
        Err(problems) => {
            let message = problems
                .first()
                .map(|problem| rule_message(&problem.rule, &labels))
                .unwrap_or_default();
            invalid!(ids => message)
        }
    };
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let query = posted_list(&LIST, form.list.as_ref());
    Ok(Redirect::to(list_url(&route!(index)?, &query, None)))
}
