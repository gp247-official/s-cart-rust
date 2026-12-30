//! Currency screen (`shop::setting/Currencies`, path `currency` as in S-Cart PHP): the currencies beside a panel to
//! add or edit one, the base flagged and only its look editable, and the dialog changing the base (ADR-shop-admin-currency-base-invariant).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-CMP-base-currency-explicit
// @aidlc-story US-SADM-currency-delete-guard
// @aidlc-story US-SADM-currency-rebase-ui
// @aidlc-adr ADR-shop-admin-currency-base-invariant

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, StateView, columns, search_texts};
use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;

use super::common::{CatalogListQuery, field_errors, list_url, posted_list, rule_message};
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::application::currency::{self, LIST, RebaseInput};
use crate::shop_admin::domain::currency_rules::{
    CODE_MAX, CurrencyInput, NAME_MAX, PRECISION_MAX, SYMBOL_MAX, THOUSANDS_MAX,
};

/// A currency as the panel posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct CurrencyForm {
    #[serde(default)]
    #[validate(max_length(500))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(50))]
    code: Option<String>,
    #[serde(default)]
    #[validate(max_length(50))]
    symbol: Option<String>,
    #[serde(default)]
    #[validate(max_length(40))]
    exchange_rate: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    precision: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    symbol_first: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    thousands: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    sort: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    /// Code of the base currency when the panel was opened.
    #[serde(default)]
    #[validate(max_length(50))]
    opened_base: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
}

impl CurrencyForm {
    /// The service input.
    fn input(&self) -> CurrencyInput {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        CurrencyInput {
            name: text(&self.name),
            code: text(&self.code),
            symbol: text(&self.symbol),
            exchange_rate: text(&self.exchange_rate),
            precision: text(&self.precision),
            symbol_first: text(&self.symbol_first),
            thousands: text(&self.thousands),
            sort: text(&self.sort),
            status: text(&self.status),
        }
    }
}

/// Currencies to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct CurrencyDeletion {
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

/// The base change as the dialog posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct RebaseForm {
    #[serde(default)]
    #[validate(max_length(20))]
    target: Option<String>,
    #[serde(default)]
    #[validate(max_length(40))]
    old_base_rate: Option<String>,
    #[serde(default)]
    confirmed: Option<bool>,
    /// Code of the base currency when the target was picked.
    #[serde(default)]
    #[validate(max_length(50))]
    opened_base: Option<String>,
}

/// A target of the base change, with the rate suggested for the outgoing base.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TargetView {
    code: String,
    name: String,
    suggested_rate: Option<String>,
}

/// Write context of the administrator. Currencies are shared by every store, so a write from another store
/// than the root one stops here with `403` (the service refuses it too, for callers that are not screens).
fn context(user: &AdminUser, scope: &AdminStore) -> laravel::Result<WriteContext> {
    if !scope.is_root() {
        return Err(laravel::abort(403));
    }
    Ok(WriteContext::admin(scope.store().clone(), user.id.clone(), true))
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
    let labels = translator().await?;
    let rows = currency::list(&query).await?.with_query_string();
    let editing = match params.edit().and_then(|id| id.parse::<i32>().ok()) {
        Some(id) => currency::find(id).await?,
        None => None,
    };
    let targets: Vec<TargetView> = currency::rebase_targets()
        .await?
        .into_iter()
        .map(|(row, suggested_rate)| TargetView {
            code: row.code,
            name: row.name,
            suggested_rate,
        })
        .collect();
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "shop::setting/Currencies",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "editing" => editing,
            "stores" => Option::<Vec<String>>::None,
            "rootStore" => scope.is_root(),
            "baseCode" => crate::compat_foundation::application::currency::base_currency_code().await?,
            "targets" => targets,
            "limits" => props! {
                "name" => NAME_MAX, "code" => CODE_MAX, "symbol" => SYMBOL_MAX, "thousands" => THOUSANDS_MAX,
                "precision" => PRECISION_MAX,
            },
        },
    ))
}

/// Adds a currency and opens it.
///
/// # Errors
///
/// `403` outside the root store; field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<CurrencyForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let id = match currency::save(
        &context(&user, &scope)?,
        None,
        &form.input(),
        form.opened_base.as_deref(),
    )
    .await?
    {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    let query = posted_list(&LIST, form.list.as_ref());
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id.to_string()))))
}

/// Saves currency `id`; of the base only its look is saved, and protected currencies refuse with a reason.
///
/// # Errors
///
/// `403` outside the root store; `404` for an unknown currency; field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-CMP-base-currency-explicit
pub async fn update(
    Params(id): Params<i32>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<CurrencyForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    if currency::find(id).await?.is_none() {
        return Err(laravel::abort(404));
    }
    let context = context(&user, &scope)?;
    if let Err(problems) = currency::save(&context, Some(id), &form.input(), form.opened_base.as_deref()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    let query = posted_list(&LIST, form.list.as_ref());
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id.to_string()))))
}

/// Deletes the selected currencies, or none with the reason the first protected one gives.
///
/// # Errors
///
/// `403` outside the root store; an error on `ids` naming the protected currency; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-currency-delete-guard
pub async fn destroy(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<CurrencyDeletion>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let deleted = match currency::delete(&context(&user, &scope)?, &form.ids).await? {
        Ok(deleted) => deleted,
        Err(problems) => {
            let message = problems
                .first()
                .map(|problem| format!("{}: {}", problem.field, rule_message(&problem.rule, &labels)))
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

/// Makes another currency the base, preserving every price.
///
/// # Errors
///
/// `403` outside the root store; field errors (`target`, `old_base_rate`, `confirmed`); database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-currency-rebase-ui
pub async fn rebase(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<RebaseForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let input = RebaseInput {
        target: form.target.clone().unwrap_or_default(),
        old_base_rate: form.old_base_rate.clone().unwrap_or_default(),
        confirmed: form.confirmed.unwrap_or(false),
        opened_base: form.opened_base.clone(),
    };
    if let Err(problems) = currency::rebase(&context(&user, &scope)?, &input).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.currency.rebase_success", &[]))?;
    Ok(Redirect::to(route!(index)?))
}
