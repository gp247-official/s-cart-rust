//! Newsletter screen (`shop::customer/Subscribers`, path `subscribe` as in S-Cart PHP): the subscribers of the
//! administrator's stores beside a panel to add or edit one.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-004
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-customer-write-service

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, StateView, columns, search_texts};
use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::common::{
    CatalogDeletion, CatalogListQuery, create_context, field_errors, list_url, owner_context, posted_list,
    store_choices, store_filter,
};
use crate::shop_admin::application::subscribe::{self, LIST, SubscriberInput};
use crate::shop_admin::domain::customer_fields::EMAIL_MAX;

/// A subscriber as the panel posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct SubscriberForm {
    #[serde(default)]
    #[validate(max_length(500))]
    email: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
}

impl SubscriberForm {
    /// The service input.
    fn input(&self) -> SubscriberInput {
        SubscriberInput {
            email: self.email.clone().unwrap_or_default(),
            status: self.status.clone().unwrap_or_default(),
        }
    }
}

/// The screen.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn index(Query(params): Query<CatalogListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = params.resolve(&LIST);
    let filter = store_filter(&scope);
    let labels = translator().await?;
    let rows = subscribe::list(&query, &filter).await?.with_query_string();
    let editing = match params.edit() {
        Some(id) => subscribe::find(id, &filter).await?,
        None => None,
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "shop::customer/Subscribers",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "editing" => editing,
            "stores" => store_choices(&scope).await?,
            "limits" => props! { "email" => EMAIL_MAX },
        },
    ))
}

/// Adds a subscriber to the administrator's store (or the store the root administrator chose).
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<SubscriberForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let context = create_context(&user, &scope, form.store_id.as_deref(), &labels).await?;
    let id = match subscribe::save(&context, None, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    let query = posted_list(&LIST, form.list.as_ref());
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id))))
}

/// Saves subscriber `id`.
///
/// # Errors
///
/// `404` for a subscriber outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn update(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<SubscriberForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(current) = subscribe::find(&id, &store_filter(&scope)).await? else {
        return Err(laravel::abort(404));
    };
    let context = owner_context(&user, &scope, &current.store_id);
    if let Err(problems) = subscribe::save(&context, Some(&id), &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    let query = posted_list(&LIST, form.list.as_ref());
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id))))
}

/// Deletes the selected subscribers the administrator may touch.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn destroy(scope: AdminStore, Valid(form): Valid<CatalogDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let deleted = subscribe::delete(&form.ids, &store_filter(&scope)).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let query = posted_list(&LIST, form.list.as_ref());
    Ok(Redirect::to(list_url(&route!(index)?, &query, None)))
}
