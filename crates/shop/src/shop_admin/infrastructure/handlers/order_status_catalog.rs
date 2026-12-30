//! The invoice of an order and the status lists (ADR-shop-admin-order-screen-composition): `order/invoice?order_id=`
//! prints an order of the administrator's stores (DO3 — PHP printed any store's), and `order_status`, `payment_status`,
//! `shipping_status` list, rename, add and delete statuses.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-adr ADR-shop-admin-order-screen-composition
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use super::common::{rule_message, store_filter};
use crate::shop_admin::application::order::queries::{self, StatusTable};
use crate::shop_admin::application::order::status_catalog::{self, CatalogRefusal, business_ids};
use crate::shop_admin::domain::problems::CatalogRule;

/// Invoice query.
#[laravel::query]
pub struct InvoiceQuery {
    #[validate(required, max_length(36))]
    order_id: String,
}

/// `GET order/invoice?order_id=` — the printable invoice.
///
/// # Errors
///
/// `404` for an order outside the administrator's stores; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn invoice(Query(query): Query<InvoiceQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let detail = queries::detail(&query.order_id, &store_filter(&scope))
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(inertia::render(
        "shop::order/OrderInvoice",
        // WHY not the whole detail: the page is printed for the customer, who must not receive the ledger or history.
        props! { "detail" => serde_json::json!({ "order": detail.order, "lines": detail.lines, "totals": detail.totals }) },
    ))
}

/// The list page of `table`.
async fn list(table: StatusTable, kind: &str, scope: &AdminStore) -> laravel::Result<Page> {
    Ok(inertia::render(
        "shop::order/OrderStatuses",
        props! {
            "kind" => kind,
            "rows" => queries::statuses(table).await?,
            "protected" => business_ids(table),
            "readOnly" => !scope.is_root(),
        },
    ))
}

/// `GET order_status`.
///
/// # Errors
///
/// Database failures.
pub async fn order_statuses(scope: AdminStore) -> laravel::Result<Page> {
    list(StatusTable::Order, "order_status", &scope).await
}

/// `GET payment_status`.
///
/// # Errors
///
/// Database failures.
pub async fn payment_statuses(scope: AdminStore) -> laravel::Result<Page> {
    list(StatusTable::Payment, "payment_status", &scope).await
}

/// `GET shipping_status`.
///
/// # Errors
///
/// Database failures.
pub async fn shipping_statuses(scope: AdminStore) -> laravel::Result<Page> {
    list(StatusTable::Shipping, "shipping_status", &scope).await
}

/// A posted status.
#[laravel::input]
#[validate(authenticated)]
pub struct StatusName {
    #[serde(default)]
    #[validate(max_length(255))]
    name: Option<String>,
    #[serde(default)]
    #[validate(min_value(1), max_value(100_000))]
    id: Option<i32>,
    #[serde(default)]
    delete: Option<bool>,
}

/// Adds (`id` absent), renames, or deletes (`delete`) a status of `table`.
async fn save(table: StatusTable, scope: &AdminStore, form: StatusName) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    if !scope.is_root() {
        // WHY: the lists have no store; a store administrator would change them for every store.
        let mut errors = InvalidInput::new();
        errors.add("id", rule_message(&CatalogRule::RootOnly, &labels));
        return Err(errors.into());
    }
    let name = form.name.unwrap_or_default();
    let outcome = match (form.id, form.delete.unwrap_or(false)) {
        (Some(id), true) => status_catalog::delete(table, id).await?,
        (Some(id), false) => status_catalog::rename(table, id, &name).await?,
        (None, _) => status_catalog::add(table, &name).await?.map(|_| ()),
    };
    if let Err(refusal) = outcome {
        let mut errors = InvalidInput::new();
        errors.add(
            if refusal == CatalogRefusal::Name { "name" } else { "id" },
            labels.get(refusal.key(), &[]),
        );
        return Err(errors.into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::back())
}

/// `POST order_status`.
///
/// # Errors
///
/// Field errors; database failures.
pub async fn save_order_status(scope: AdminStore, Valid(form): Valid<StatusName>) -> laravel::Result<Redirect> {
    save(StatusTable::Order, &scope, form).await
}

/// `POST payment_status`.
///
/// # Errors
///
/// Field errors; database failures.
pub async fn save_payment_status(scope: AdminStore, Valid(form): Valid<StatusName>) -> laravel::Result<Redirect> {
    save(StatusTable::Payment, &scope, form).await
}

/// `POST shipping_status`.
///
/// # Errors
///
/// Field errors; database failures.
pub async fn save_shipping_status(scope: AdminStore, Valid(form): Valid<StatusName>) -> laravel::Result<Redirect> {
    save(StatusTable::Shipping, &scope, form).await
}
