//! Money actions of the order detail (ADR-shop-admin-order-payment-ledger-seam, ADR-shop-admin-order-screen-composition):
//! record a payment or a refund by hand, and open a payment request for what is owed (`order.balance`) or to give
//! money back (`order.refund`) — the latter also needs the permission of the payment request screen.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-payment-ledger
// @aidlc-story US-SADM-order-payment-request-balance
// @aidlc-story US-SADM-order-payment-request-refund
// @aidlc-adr ADR-shop-admin-order-payment-ledger-seam
// @aidlc-adr ADR-shop-admin-order-screen-composition

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::domain::admin_path::AdminPath;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::kernel::StoreId;
use gp247_core::rbac::application::access::AdminAccess;
use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::{Dates, ToSpan};
use laravel::validation::InvalidInput;

use super::common::{owner_context, rule_message};
use crate::payment_request::application::gateway_flow::issue_link;
use crate::payment_request::application::public_link::LinkCipher;
use crate::payment_request::application::records::find_request;
use crate::payment_request::application::service::{PaymentContext, create};
use crate::payment_request::domain::rules::RequestDraft;
use crate::shop_admin::application::order::ledger::{Entry, Source, record_by_hand};
use crate::shop_admin::application::order::purposes::{ORDER_BALANCE, ORDER_REFUND, SUBJECT_ORDER, over_message};
use crate::shop_admin::application::order::queries::OrderMoney;
use crate::shop_admin::application::order::record::append_history;
use crate::shop_admin::domain::order::history::payment_request_created;
use crate::shop_admin::domain::order::ledger::{EntryKind, check_amount};
use crate::shop_admin::domain::problems::CatalogRule;

/// A payment or refund typed on the detail.
#[laravel::input]
#[validate(authenticated)]
pub struct MoneyForm {
    #[validate(required, min_value(0.01), max_value(500_000_000_000))]
    amount: Decimal,
    #[serde(default)]
    #[validate(max_length(19))]
    paid_at: Option<String>,
    #[serde(default)]
    #[validate(max_length(100))]
    method: Option<String>,
    #[serde(default)]
    #[validate(max_length(300))]
    note: Option<String>,
}

/// A request to open.
#[laravel::input]
#[validate(authenticated)]
pub struct RequestForm {
    #[validate(required, one_of(["balance", "refund"]))]
    kind: String,
}

/// Facts of the order an action needs.
#[derive(Debug, db::FromRow)]
struct OrderFacts {
    store_id: String,
    currency: String,
    total: Decimal,
    received: Decimal,
    first_name: String,
    last_name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    status: i32,
}

/// The order `id` when the administrator may touch it.
async fn facts(id: &str, scope: &AdminStore) -> laravel::Result<OrderFacts> {
    db::query!(
        "SELECT COALESCE(store_id, '1') AS store_id, currency, COALESCE(total, 0) AS total, COALESCE(received, 0) AS received,
                first_name, last_name, email, phone, status
         FROM gp247_shop_order WHERE id = {id}"
    )
    .select_as::<OrderFacts>()
    .await?
    .into_iter()
    .next()
    .filter(|o| scope.may_touch(&o.store_id))
    .ok_or_else(|| laravel::abort(404))
}

/// A refusal shown on the detail.
async fn refused(key: &str) -> laravel::Result<Redirect> {
    let mut errors = InvalidInput::new();
    errors.add("order", translator().await?.get(key, &[]));
    Err(errors.into())
}

/// A real date `YYYY-MM-DD` or date-time `YYYY-MM-DD HH:MM[:SS]`, as `YYYY-MM-DD HH:MM:SS`; anything else is `None`.
fn moment(text: &str) -> Option<String> {
    let text = text.trim().replace(' ', "T");
    if text.len() == 10 {
        let day = text.parse::<laravel::time::civil::Date>().ok()?;
        return Some(format!("{day} 00:00:00"));
    }
    let at = text.parse::<laravel::time::civil::DateTime>().ok()?;
    Some(at.strftime("%Y-%m-%d %H:%M:%S").to_string())
}

/// Records money typed by an administrator.
async fn record_money(
    id: String,
    user: AdminUser,
    scope: AdminStore,
    form: MoneyForm,
    kind: EntryKind,
) -> laravel::Result<Redirect> {
    let order = facts(&id, &scope).await?;
    // WHY the order's currency: VND / JPY take no decimals, other currencies at most their precision.
    let precision = i64::from(OrderMoney::load().await?.precision(&order.currency));
    if check_amount(&form.amount).is_err() || form.amount.normalized().fractional_digit_count() > precision {
        let mut errors = InvalidInput::new();
        errors.add("amount", rule_message(&CatalogRule::NotNumber, &translator().await?));
        return Err(errors.into());
    }
    let typed = form.paid_at.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let paid_at = match typed {
        Some(text) => match moment(text) {
            Some(at) => Some(at),
            None => {
                let mut errors = InvalidInput::new();
                errors.add("paid_at", rule_message(&CatalogRule::NotDate, &translator().await?));
                return Err(errors.into());
            }
        },
        None => None,
    };
    let context = owner_context(&user, &scope, &order.store_id);
    let entry = Entry {
        kind,
        amount: form.amount,
        method: form.method.filter(|m| !m.trim().is_empty()),
        reference: None,
        paid_at,
        note: form.note,
        source: Source::Manual,
        history: None,
    };
    if let Err(rule) = record_by_hand(&context, &id, entry).await? {
        return refused(rule.key()).await;
    }
    inertia::flash(STATUS_FLASH, translator().await?.get("action.update_success", &[]))?;
    Ok(Redirect::back())
}

/// `POST order/detail/{id}/payment` — records a payment by hand.
///
/// # Errors
///
/// `404` for another store's order; an `order` error when the accounting period is closed.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
pub async fn payment(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<MoneyForm>,
) -> laravel::Result<Redirect> {
    record_money(id, user, scope, form, EntryKind::Payment).await
}

/// `POST order/detail/{id}/refund` — records a refund by hand (at most what was received).
///
/// # Errors
///
/// As [`payment`]; an `order` error above what was received.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
pub async fn refund(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<MoneyForm>,
) -> laravel::Result<Redirect> {
    record_money(id, user, scope, form, EntryKind::Refund).await
}

/// Whether `user` may write on the payment request screen.
async fn may_request(user: &AdminUser) -> laravel::Result<bool> {
    let access = AdminAccess::for_user(Some(user)).await?;
    let path =
        AdminPath::parse("payment_request").map_err(|_| laravel::Error::msg("payment request path is malformed"))?;
    Ok(access.check(Some(user), "POST", Some(&path), None).await?.is_allowed())
}

/// `POST order/detail/{id}/payment_request` — opens a request for what the order owes (with its pay link) or to give
/// money back, then shows it.
///
/// # Errors
///
/// `403` without the permission of the payment request screen; `404` for another store's order; an `order` error when
/// nothing is owed / received or the request is refused.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-request-balance
pub async fn payment_request(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<RequestForm>,
) -> laravel::Result<Redirect> {
    if !may_request(&user).await? {
        return Err(laravel::abort(403));
    }
    let order = facts(&id, &scope).await?;
    let balance = form.kind == "balance";
    let amount = if balance {
        order.total.clone() - &order.received
    } else {
        order.received.clone()
    };
    if amount <= Decimal::from(0) {
        if !balance {
            return refused("admin.order.refund_over_received").await;
        }
        let mut errors = InvalidInput::new();
        errors.add("order", over_message(&order.currency, &Decimal::from(0)).await);
        return Err(errors.into());
    }
    let labels = translator().await?;
    let purpose = if balance { ORDER_BALANCE } else { ORDER_REFUND };
    let draft = RequestDraft {
        direction: if balance { "in" } else { "out" }.to_string(),
        purpose: purpose.to_string(),
        amount: amount.to_string(),
        currency: order.currency.clone(),
        subject_type: SUBJECT_ORDER.to_string(),
        subject_id: id.clone(),
        party_name: [Some(order.first_name.clone()), order.last_name.clone()]
            .into_iter()
            .flatten()
            .filter(|p| !p.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        party_email: order.email.clone().unwrap_or_default(),
        party_phone: order.phone.clone().unwrap_or_default(),
        description: labels.get(
            if balance {
                "admin.order.payment_request_desc_balance"
            } else {
                "admin.order.payment_request_desc_refund"
            },
            &[("id", &id)],
        ),
        expires_at: balance.then(|| laravel::now().plus(7.days()).timestamp()),
    };
    let context = PaymentContext::load().await?;
    let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| scope.store().clone());
    let request_id = match create(&context, &store, &draft, Some(&user.id)).await? {
        Ok(request_id) => request_id,
        Err(problems) => {
            let problem = problems.first();
            let message = problem.and_then(|p| p.message.clone()).map_or_else(
                || {
                    problem.map_or_else(String::new, |p| {
                        labels.get(&format!("admin.payment_request.rule.{}", p.rule.code()), &[])
                    })
                },
                |key| labels.get(&key, &[]),
            );
            let mut errors = InvalidInput::new();
            errors.add("order", message);
            return Err(errors.into());
        }
    };
    if balance {
        // WHY not fatal: the request exists; its screen can issue the link once the site has its secret key.
        if let Some(row) = find_request(request_id, None).await? {
            let issued = match laravel::resolve::<LinkCipher>().await {
                Ok(cipher) => issue_link(&context, &cipher, &row, &user.id)
                    .await
                    .map(|r| r.map(|_| ())),
                Err(error) => Err(error),
            };
            match issued {
                Ok(Ok(())) => {}
                Ok(Err(rule)) => tracing::warn!(
                    request = request_id,
                    ?rule,
                    "the pay link of an order request was not issued"
                ),
                Err(error) => {
                    tracing::warn!(request = request_id, %error, "the pay link of an order request was not issued")
                }
            }
        }
    }
    let content = payment_request_created(request_id, purpose, &amount.to_string(), &order.currency);
    let (user_id, status) = (user.id.clone(), order.status);
    db::transaction(async |tx| append_history(tx, &id, &content, &user_id, status).await.map(|_| ())).await?;
    let prefix = laravel::config()
        .section::<gp247_core::compat_foundation::infrastructure::provider::CoreConfig>()
        .admin_prefix
        .trim_matches('/')
        .to_string();
    Ok(Redirect::to(format!("/{prefix}/payment_request/{request_id}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_dates_and_date_times_are_kept() {
        assert_eq!(moment("2026-12-10").as_deref(), Some("2026-12-10 00:00:00"));
        assert_eq!(moment("2026-12-10T08:30").as_deref(), Some("2026-12-10 08:30:00"));
        assert_eq!(moment("2026-12-10 08:30:15").as_deref(), Some("2026-12-10 08:30:15"));
        for bad in ["10/12/2026", "2026-02-30", "2026-12-10 25:99", "2026-12-10 0"] {
            assert_eq!(moment(bad), None, "{bad}");
        }
    }
}
