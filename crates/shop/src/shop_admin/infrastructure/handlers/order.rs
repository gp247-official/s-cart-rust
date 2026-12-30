//! Order screens (ADR-shop-admin-order-screen-composition): the list `order` and the detail `order/detail/{id}` with
//! its actions posted under the detail path — status, shipping status, delete, run failed side effects again. Every
//! read and write is limited to the administrator's stores (another store's order is `404`).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-SADM-order-cancel-restock
// @aidlc-story US-SADM-order-delete-money-guard
// @aidlc-story US-SADM-order-finalized-lock
// @aidlc-story US-shop-admin-order-side-effects-durable
// @aidlc-adr ADR-shop-admin-order-screen-composition

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::domain::list_query::ListParams;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::kernel::StoreId;
use gp247_core::rbac::infrastructure::handlers::common::{StateView, columns, search_texts};
use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use super::common::{owner_context, store_choices, store_filter};
use super::order_edit::{address_props, form_props, option_groups};
use crate::payment_request::application::queries::of_subject;
use crate::shop_admin::application::order::effects::{retry, warnings};
use crate::shop_admin::application::order::placed::language_of;
use crate::shop_admin::application::order::purposes::SUBJECT_ORDER;
use crate::shop_admin::application::order::queries::{self, LIST, ListFilters, OrderMoney, StatusTable};
use crate::shop_admin::application::order::record::{append_history, lock_order};
use crate::shop_admin::application::order::remove::delete_order;
use crate::shop_admin::application::order::settings::OrderSettings;
use crate::shop_admin::application::order::status::{change_shipping_status, change_status};
use crate::shop_admin::domain::order::OrderRule;
use crate::shop_admin::domain::order::history::MAIL_RESENT;
use crate::storefront::application::order_mail::{Resent, resend};

/// List state and filters of the order list.
#[laravel::query]
pub struct OrderListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    #[validate(min_value(0), max_value(1000))]
    status: Option<i32>,
    #[validate(max_length(10))]
    from: Option<String>,
    #[validate(max_length(10))]
    to: Option<String>,
}

/// A calendar date `YYYY-MM-DD`, or nothing (an impossible date such as `2026-02-30` is dropped).
fn date(text: Option<String>) -> Option<String> {
    let text = text?.trim().to_string();
    (text.len() == 10)
        .then(|| text.parse::<laravel::time::civil::Date>().ok())
        .flatten()
        .map(|d| d.to_string())
}

/// `GET order` — the list.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn index(Query(params): Query<OrderListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = LIST.resolve(&ListParams {
        q: params.q.as_deref(),
        sort: params.sort.as_deref(),
        dir: params.dir.as_deref(),
        page: params.page,
        per_page: params.per_page,
    });
    let filters = ListFilters {
        status: params.status.filter(|s| *s > 0),
        from: date(params.from),
        to: date(params.to),
    };
    let labels = translator().await?;
    let rows = queries::list(&query, &store_filter(&scope), &filters)
        .await?
        .with_query_string();
    // WHY: the email column follows the shop's customer fields, as on the forms.
    let email = OrderSettings::load(scope.store()).await?.shows("email");
    let shown: Vec<_> = LIST
        .columns
        .iter()
        .zip(columns(&LIST, &labels))
        .filter(|(column, _)| email || column.key != "email")
        .map(|(_, view)| view)
        .collect();
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "shop::order/Orders",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => shown,
            "searchHint" => search_hint,
            "noResult" => no_result,
            "filters" => serde_json::json!({ "status": filters.status, "from": filters.from, "to": filters.to }),
            "statuses" => queries::statuses(StatusTable::Order).await?,
            "paymentStatuses" => queries::statuses(StatusTable::Payment).await?,
            "shippingStatuses" => queries::statuses(StatusTable::Shipping).await?,
            "stores" => store_choices(&scope).await?,
        },
    ))
}

/// Payment requests listed on an order, newest first.
const REQUESTS_SHOWN: u64 = 20;

/// `GET order/detail/{id}` — one order.
///
/// # Errors
///
/// `404` for an order outside the administrator's stores; database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn show(Params(id): Params<String>, scope: AdminStore) -> laravel::Result<Page> {
    let detail = queries::detail(&id, &store_filter(&scope))
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let order = &detail.order;
    let money = OrderMoney::load().await?;
    let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| scope.store().clone());
    let address: BTreeMap<String, String> = [
        ("city", &order.city),
        ("district", &order.district),
        ("ward", &order.ward),
        ("address1", &order.address1),
        ("address2", &order.address2),
        ("address3", &order.address3),
        ("country", &order.country),
        ("postcode", &order.postcode),
    ]
    .into_iter()
    .map(|(field, value)| (field.to_string(), value.clone().unwrap_or_default()))
    .collect();
    let now = laravel::now().timestamp();
    let requests: Vec<serde_json::Value> = of_subject(SUBJECT_ORDER, &order.id, REQUESTS_SHOWN)
        .await?
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.id, "direction": row.direction, "amount": money.shown(&row.currency, &row.amount, false),
                "currency": row.currency, "status": row.to_domain().display_status(now).as_str(),
            })
        })
        .collect();
    let mut groups = BTreeMap::new();
    if !detail.locked {
        let ids: Vec<String> = detail.lines.iter().map(|l| l.product_id.clone()).collect();
        groups = option_groups(&ids).await?;
    }
    let address = address_props(&store, address, order.address_meta.as_deref()).await?;
    Ok(inertia::render(
        "shop::order/OrderDetail",
        props! {
            "form" => form_props(&store).await?,
            "address" => address,
            "optionGroups" => groups,
            "paymentRequests" => requests,
            "detail" => detail,
            "effects" => warnings(&id).await?,
            "shipment" => crate::shop_shipping::infrastructure::admin_shipment::panel(&id, &scope).await?,
            "statuses" => queries::statuses(StatusTable::Order).await?,
            "paymentStatuses" => queries::statuses(StatusTable::Payment).await?,
            "shippingStatuses" => queries::statuses(StatusTable::Shipping).await?,
        },
    ))
}

/// Posted status.
#[laravel::input]
#[validate(authenticated)]
pub struct StatusForm {
    #[validate(required, min_value(1), max_value(100_000))]
    status: i32,
}

/// The store of order `id` when the administrator may touch it.
async fn order_store(id: &str, scope: &AdminStore) -> laravel::Result<String> {
    let store = laravel::db::query!("SELECT COALESCE(store_id, '1') FROM gp247_shop_order WHERE id = {id}")
        .scalar::<String>()
        .await?
        .filter(|s| scope.may_touch(s))
        .ok_or_else(|| laravel::abort(404))?;
    Ok(store)
}

/// A business refusal as an error of the `order` field (the screen shows it as a toast).
async fn refused(rule: &OrderRule) -> laravel::Result<Redirect> {
    let mut errors = InvalidInput::new();
    errors.add("order", translator().await?.get(rule.key(), &[]));
    Err(errors.into())
}

/// `POST order/detail/{id}/status` — changes the order status (the one seam; side effects run after the commit).
///
/// # Errors
///
/// `404` for another store's order; an `order` error for a refusal (unknown status, not enough stock to reopen).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-cancel-restock
pub async fn status(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<StatusForm>,
) -> laravel::Result<Redirect> {
    let store = order_store(&id, &scope).await?;
    let context = owner_context(&user, &scope, &store);
    if let Err(rule) = change_status(&context, &id, form.status, None).await? {
        return refused(&rule).await;
    }
    inertia::flash(STATUS_FLASH, translator().await?.get("action.update_success", &[]))?;
    Ok(Redirect::back())
}

/// `POST order/detail/{id}/shipping_status` — sets the shipping status by hand.
///
/// # Errors
///
/// As [`status`].
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn shipping_status(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<StatusForm>,
) -> laravel::Result<Redirect> {
    let store = order_store(&id, &scope).await?;
    let context = owner_context(&user, &scope, &store);
    if let Err(rule) = change_shipping_status(&context, &id, form.status).await? {
        return refused(&rule).await;
    }
    inertia::flash(STATUS_FLASH, translator().await?.get("action.update_success", &[]))?;
    Ok(Redirect::back())
}

/// `POST order/detail/{id}/delete` — deletes the order unless money was recorded or goods left.
///
/// # Errors
///
/// As [`status`]; the refusal says why and suggests canceling.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-delete-money-guard
pub async fn destroy(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
) -> laravel::Result<Redirect> {
    let store = order_store(&id, &scope).await?;
    let context = owner_context(&user, &scope, &store);
    if let Err(rule) = delete_order(&context, &id).await? {
        return refused(&rule).await;
    }
    inertia::flash(STATUS_FLASH, translator().await?.get("action.delete_success", &[]))?;
    Ok(Redirect::to(route!(index)?))
}

/// `POST order/detail/{id}/effects/{effect}/retry` — runs the failed side effects of a status change again.
///
/// # Errors
///
/// `404` for another store's order or an effect that is not failed.
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
pub async fn retry_effect(Params((id, effect)): Params<(String, i64)>, scope: AdminStore) -> laravel::Result<Redirect> {
    let store = order_store(&id, &scope).await?;
    let store = StoreId::parse(&store).unwrap_or_else(|_| scope.store().clone());
    if let Err(rule) = retry(&store, &id, effect).await? {
        return refused(&rule).await;
    }
    inertia::flash(
        STATUS_FLASH,
        translator().await?.get("admin.order.effects_retried", &[]),
    )?;
    Ok(Redirect::back())
}

/// `POST order/mail/{id}` — sends the message about the order to its customer again (S-Cart PHP `order.send_mail`), in
/// the language they ordered in, and writes it in the history.
///
/// # Errors
///
/// `404` for another store's order; an `order` error when the store sends no messages or the order has no address;
/// database or mail failures.
///
/// AI-DLC: unit storefront · story US-SADM-003
pub async fn resend_mail(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
) -> laravel::Result<Redirect> {
    let store = order_store(&id, &scope).await?;
    let store = StoreId::parse(&store).unwrap_or_else(|_| scope.store().clone());
    let ordered_in = language_of(&id).await?;
    let refusal = match resend(&store, &id, &ordered_in).await? {
        Resent::Sent => None,
        Resent::MailOff => Some("admin.order.mail_off"),
        Resent::NoAddress => Some("admin.order.mail_no_address"),
    };
    if let Some(key) = refusal {
        let mut errors = InvalidInput::new();
        errors.add("order", translator().await?.get(key, &[]));
        return Err(errors.into());
    }
    let (order, admin) = (id.as_str(), user.id.as_str());
    laravel::db::transaction(async |tx| {
        if let Some(locked) = lock_order(tx, &store, order).await? {
            append_history(tx, order, MAIL_RESENT, admin, locked.status).await?;
        }
        Ok(())
    })
    .await?;
    inertia::flash(STATUS_FLASH, translator().await?.get("admin.order.mail_resent", &[]))?;
    Ok(Redirect::back())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_calendar_dates_filter_the_list() {
        assert_eq!(date(Some(" 2026-12-10 ".into())).as_deref(), Some("2026-12-10"));
        assert_eq!(date(Some("2026/12/10".into())), None);
        assert_eq!(date(Some("x".into())), None);
        assert_eq!(date(Some("2026-02-30".into())), None);
        assert_eq!(date(Some("2026-13-45".into())), None);
        assert_eq!(date(None), None);
    }
}
