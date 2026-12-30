//! The payment requests screen (`shop::payment/Requests`, `shop::payment/Request`; S-Cart PHP `PaymentRequestManager`):
//! list, create, change, money by hand ("Received" / "Paid"), cancel, payment link, refunds through the gateway and
//! from a source. Money going out needs the separate permission on `payment_request_settle_out`, checked here.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-admin-screen
// @aidlc-story US-payment-request-public-pay-link
// @aidlc-story US-payment-request-gateway-refund
// @aidlc-story US-payment-request-refund-source
// @aidlc-adr ADR-payment-request-admin-and-pay-page

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_core::admin_shell::domain::admin_path::AdminPath;
use gp247_core::admin_shell::domain::list_query::ListParams;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::rbac::application::access::AdminAccess;
use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use serde::Serialize;

use super::routes::SETTLE_OUT_PATH;
use crate::payment_request::application::currency::choices;
use crate::payment_request::application::gateway_flow::{
    issue_link, left_to_refund, refund_from_source, refund_sources, refund_via_gateway,
};
use crate::payment_request::application::guard::guarded;
use crate::payment_request::application::ledger::{ManualEntry, record_manual};
use crate::payment_request::application::public_link::{LinkCipher, token_of};
use crate::payment_request::application::queries::{LIST, ListFilters, admin_names, list};
use crate::payment_request::application::records::{
    MovementRow, RequestRow, find_request, holds_money, movements_of, now,
};
use crate::payment_request::application::service::{self as requests, PaymentContext, cancel, create, store_of};
use crate::payment_request::contract::SubjectView;
use crate::payment_request::domain::link::check_payable;
use crate::payment_request::domain::model::{Direction, DisplayStatus, MovementType, PaymentMovement};
use crate::payment_request::domain::rules::{PaymentRule, Problem, RequestDraft};
use crate::shop_admin::infrastructure::handlers::common::store_choices;

/// Query of the list.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[laravel::query]
pub struct RequestListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    direction: Option<String>,
    status: Option<String>,
    purpose: Option<String>,
    store: Option<String>,
}

/// A request as the form posts it.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[laravel::input]
#[validate(authenticated)]
pub struct RequestForm {
    #[validate(required, max_length(3))]
    direction: String,
    #[validate(required, max_length(64))]
    purpose: String,
    #[validate(required, max_length(30))]
    amount: String,
    #[validate(required, max_length(3))]
    currency: String,
    #[serde(default)]
    #[validate(max_length(64))]
    subject_type: Option<String>,
    #[serde(default)]
    #[validate(max_length(64))]
    subject_id: Option<String>,
    #[serde(default)]
    #[validate(max_length(191))]
    party_name: Option<String>,
    #[serde(default)]
    #[validate(email, max_length(191))]
    party_email: Option<String>,
    #[serde(default)]
    #[validate(max_length(50))]
    party_phone: Option<String>,
    #[serde(default)]
    #[validate(max_length(5000))]
    description: Option<String>,
    #[serde(default)]
    #[validate(max_length(40))]
    expires_at: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
}

/// Money recorded by hand.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[laravel::input]
#[validate(authenticated)]
pub struct ManualForm {
    #[validate(required, max_length(30))]
    amount: String,
    #[serde(default)]
    #[validate(max_length(191))]
    reference: Option<String>,
    #[serde(default)]
    #[validate(max_length(40))]
    paid_at: Option<String>,
    #[serde(default)]
    #[validate(max_length(2000))]
    note: Option<String>,
}

/// A refund of one collection.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[laravel::input]
#[validate(authenticated)]
pub struct RefundForm {
    #[validate(required)]
    movement_id: i64,
    #[validate(required, max_length(30))]
    refund_amount: String,
}

/// A refund of a source payment.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[laravel::input]
#[validate(authenticated)]
pub struct SourceRefundForm {
    #[validate(required, max_length(32))]
    gateway: String,
    #[validate(required, max_length(191))]
    gateway_ref: String,
    #[validate(required, max_length(30))]
    source_amount: String,
}

/// `text` as an instant: RFC 3339, or a `datetime-local` value read as UTC.
fn instant(text: Option<&str>) -> Result<Option<Timestamp>, ()> {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if let Ok(at) = text.parse::<Timestamp>() {
        return Ok(Some(at));
    }
    text.parse::<laravel::time::civil::DateTime>()
        .ok()
        .and_then(|local| local.in_tz("UTC").ok())
        .map(|zoned| Some(zoned.timestamp()))
        .ok_or(())
}

impl RequestForm {
    /// The draft the service checks; a malformed due time is reported on its field.
    fn draft(&self, labels: &Translator) -> Result<RequestDraft, InvalidInput> {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        let expires_at = instant(self.expires_at.as_deref())
            .map_err(|()| rule_error("expires_at", PaymentRule::InvalidDate, labels))?;
        Ok(RequestDraft {
            direction: self.direction.clone(),
            purpose: self.purpose.clone(),
            amount: self.amount.clone(),
            currency: self.currency.clone(),
            subject_type: text(&self.subject_type),
            subject_id: text(&self.subject_id),
            party_name: text(&self.party_name),
            party_email: text(&self.party_email),
            party_phone: text(&self.party_phone),
            description: text(&self.description),
            expires_at,
        })
    }
}

/// Field errors of `problems`, in the administrator's language.
fn field_errors(problems: &[Problem], labels: &Translator) -> InvalidInput {
    let mut errors = InvalidInput::new();
    for problem in problems {
        let message = problem.message.as_deref().map_or_else(
            || labels.get(&format!("admin.payment_request.rule.{}", problem.rule.code()), &[]),
            |text| labels.get(text, &[]),
        );
        errors.add(problem.field, message);
    }
    errors
}

/// One error on `field`.
fn rule_error(field: &'static str, rule: PaymentRule, labels: &Translator) -> InvalidInput {
    field_errors(&[Problem::new(field, rule)], labels)
}

/// The store filter of the administrator (`None`: every store).
fn store_filter(scope: &AdminStore) -> Option<String> {
    scope.record_filter().map(|s| s.as_str().to_string())
}

/// Request `id` when the administrator may see it; `404` otherwise.
async fn visible(id: i64, scope: &AdminStore) -> laravel::Result<RequestRow> {
    find_request(id, store_filter(scope).as_deref())
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Whether `user` holds the permission to move money out (the sibling path, never covered by the screen wildcard).
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
async fn may_settle_out(user: &AdminUser) -> laravel::Result<bool> {
    let access = AdminAccess::for_user(Some(user)).await?;
    let path = AdminPath::parse(SETTLE_OUT_PATH).map_err(|_| laravel::Error::msg("settle-out path is malformed"))?;
    Ok(access.check(Some(user), "POST", Some(&path), None).await?.is_allowed())
}

/// Refuses with `403` unless `user` may move money out.
async fn require_settle_out(user: &AdminUser, request: i64, action: &str) -> laravel::Result<()> {
    if may_settle_out(user).await? {
        return Ok(());
    }
    tracing::warn!(action, request, admin = %user.id, "money out refused: no settle-out permission");
    Err(laravel::abort(403))
}

/// Screen URL of request `id`.
fn show_url(id: i64) -> laravel::Result<String> {
    route!(show, id)
}

/// A request of the list.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListItem {
    #[serde(flatten)]
    row: RequestRow,
    display_status: DisplayStatus,
    purpose_label: String,
    creator: Option<String>,
    url: String,
}

/// The list.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn index(Query(params): Query<RequestListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let labels = translator().await?;
    let context = PaymentContext::load().await?;
    let query = LIST.resolve(&ListParams {
        q: params.q.as_deref(),
        sort: params.sort.as_deref(),
        dir: params.dir.as_deref(),
        page: params.page,
        per_page: params.per_page,
    });
    let filters = ListFilters {
        direction: params
            .direction
            .as_deref()
            .and_then(Direction::parse)
            .map(|d| d.as_str().to_string()),
        status: params.status.as_deref().and_then(parse_status),
        purpose: params.purpose.clone().filter(|p| !p.trim().is_empty()),
    };
    // WHY: an administrator bound to a store always sees that store; only one who sees every store may narrow it.
    let chosen_store = params
        .store
        .clone()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let store = store_filter(&scope).or_else(|| chosen_store.clone());
    let at = now();
    let page = list(&query, &filters, store.as_deref(), at).await?.with_query_string();
    let creators: Vec<String> = page.items().iter().filter_map(|r| r.created_by.clone()).collect();
    let names = admin_names(&creators).await?;
    let mut urls = std::collections::BTreeMap::new();
    for row in page.items() {
        urls.insert(row.id, show_url(row.id)?);
    }
    let rows = page.map(|row| ListItem {
        display_status: row.to_domain().display_status(at),
        purpose_label: labels.get(&context.purposes.label_key(&row.purpose), &[]),
        creator: row.created_by.as_ref().and_then(|id| names.get(id).cloned()),
        url: urls.remove(&row.id).unwrap_or_default(),
        row,
    });
    let purposes = context.purposes.options(scope.store(), &context.snapshot).await;
    Ok(inertia::render(
        "shop::payment/Requests",
        props! {
            "rows" => rows,
            "filters" => serde_json::json!({
                "q": query.keyword, "direction": filters.direction, "status": params.status, "purpose": filters.purpose,
                "store": chosen_store,
                "sort": query.sort, "dir": query.dir,
            }),
            "purposes" => purposes.iter().map(|p| serde_json::json!({
                "value": p.value, "label": labels.get(&p.label_key, &[]),
            })).collect::<Vec<_>>(),
            "showStore" => scope.record_filter().is_none(),
            "stores" => store_choices(&scope).await?,
            "urls" => serde_json::json!({ "index": route!(index)?, "create": route!(create_page)? }),
        },
    ))
}

/// Display status of a filter value.
fn parse_status(value: &str) -> Option<DisplayStatus> {
    match value {
        "open" => Some(DisplayStatus::Open),
        "partially_settled" => Some(DisplayStatus::PartiallySettled),
        "settled" => Some(DisplayStatus::Settled),
        "cancelled" => Some(DisplayStatus::Cancelled),
        "expired" => Some(DisplayStatus::Expired),
        _ => None,
    }
}

/// A movement as the detail shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MovementView {
    #[serde(flatten)]
    row: MovementRow,
    recorder: Option<String>,
    refundable: Option<String>,
}

/// Props shared by the create and detail pages.
async fn form_props(
    context: &PaymentContext,
    scope: &AdminStore,
    labels: &Translator,
) -> laravel::Result<serde_json::Value> {
    let purposes = context.purposes.options(scope.store(), &context.snapshot).await;
    let purposes: Vec<serde_json::Value> = purposes
        .into_iter()
        .filter(|p| p.by_hand)
        .map(|p| {
            let subject = p.subject.map(|s| {
                serde_json::json!({
                    "types": s.types.iter().map(|(v, l)| serde_json::json!({ "value": v, "label": labels.get(l, &[]) })).collect::<Vec<_>>(),
                    "label": labels.get(&s.label_key, &[]),
                    "help": s.help_key.map(|h| labels.get(&h, &[])),
                })
            });
            serde_json::json!({ "value": p.value, "label": labels.get(&p.label_key, &[]), "directions": p.directions, "subject": subject })
        })
        .collect();
    let (currencies, base) = choices().await?;
    Ok(serde_json::json!({
        "purposes": purposes,
        "currencies": currencies,
        "defaultCurrency": base,
        "stores": store_choices(scope).await?,
        "urls": { "index": route!(index)?, "store": route!(store)?, "create": route!(create_page)? },
    }))
}

/// The form of a new request.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn create_page(scope: AdminStore, Authenticated(user): Authenticated<AdminUser>) -> laravel::Result<Page> {
    let labels = translator().await?;
    let context = PaymentContext::load().await?;
    Ok(inertia::render(
        "shop::payment/Request",
        props! {
            "form" => form_props(&context, &scope, &labels).await?,
            "request" => serde_json::Value::Null,
            "canSettleOut" => may_settle_out(&user).await?,
        },
    ))
}

/// The detail of request `id`: summary, movements, money by hand, link, refunds.
///
/// # Errors
///
/// `404` outside the administrator's stores; database or translation failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn show(
    Params(id): Params<i64>,
    scope: AdminStore,
    Authenticated(user): Authenticated<AdminUser>,
) -> laravel::Result<Page> {
    let row = visible(id, &scope).await?;
    let labels = translator().await?;
    let context = PaymentContext::load().await?;
    let cipher = laravel::resolve::<LinkCipher>().await?;
    let request = row.to_domain();
    let store = store_of(&row);
    let at = now();
    let rows = movements_of(id).await?;
    let domain: Vec<PaymentMovement> = rows.iter().map(MovementRow::to_domain).collect();
    let running = context.gateways.running(&store, &context.snapshot);
    let mut left = std::collections::HashMap::new();
    for movement in domain.iter().filter(|m| m.kind == MovementType::Collect) {
        left.insert(movement.id, left_to_refund(&context, &row, movement, &domain).await?);
    }
    let mut people: Vec<String> = rows.iter().filter_map(|m| m.admin_id.clone()).collect();
    people.extend(row.created_by.clone());
    people.extend(row.cancelled_by.clone());
    let names = admin_names(&people).await?;
    let movements: Vec<MovementView> = rows
        .iter()
        .zip(&domain)
        .map(|(m, d)| {
            let refunds = d.kind == MovementType::Collect
                && d.gateway_ref.as_deref().is_some_and(|r| !r.is_empty())
                && running.iter().any(|g| g.key == d.gateway && g.refunds);
            MovementView {
                recorder: m.admin_id.as_ref().and_then(|a| names.get(a).cloned()),
                refundable: refunds.then(|| left.get(&d.id).map(ToString::to_string).unwrap_or_default()),
                row: m.clone(),
            }
        })
        .collect();
    let settleable = context
        .purposes
        .available(&request.purpose, &store, &context.snapshot)
        .await;
    let subject: Option<SubjectView> = match context.purposes.purpose(&request.purpose) {
        Some(purpose) => guarded(purpose.describe_subject(&request)).await.unwrap_or_else(|_| {
            tracing::error!(purpose = %request.purpose, request = id, "payment purpose owner panicked describing a subject");
            None
        }),
        None => None,
    };
    // WHY ok(): with the storefront routes switched off there is no link page, so no link (as PHP without `front`).
    let public_url = token_of(&cipher, &row).and_then(|token| super::pay::link_url(&token).ok());
    let link_page = super::pay::link_page_available();
    let sources = refund_sources(&context, &row).await?;
    let detail = serde_json::json!({
            "row": row,
            "displayStatus": request.display_status(at),
            "purposeLabel": labels.get(&context.purposes.label_key(&row.purpose), &[]),
            "purposeAvailable": settleable,
            "outstanding": request.outstanding().to_string(),
            "locked": holds_money(id).await?,
            "creator": row.created_by.as_ref().and_then(|a| names.get(a).cloned()),
            "canceller": row.cancelled_by.as_ref().and_then(|a| names.get(a).cloned()),
            "subject": subject,
            "publicUrl": public_url,
            "linkAllowed": link_page && check_payable(&request, settleable, at).is_ok(),
            "movements": movements,
            "sources": sources,
            "urls": {
                "update": route!(update, id)?, "manual": route!(record, id)?, "cancel": route!(cancel_request, id)?,
                "link": route!(link, id)?, "refund": route!(refund, id)?, "sourceRefund": route!(source_refund, id)?,
            },
    });
    Ok(inertia::render(
        "shop::payment/Request",
        props! {
            "form" => form_props(&context, &scope, &labels).await?,
            "request" => detail,
            "canSettleOut" => may_settle_out(&user).await?,
        },
    ))
}

/// Creates a request in the administrator's store (the root administrator of several stores chooses one).
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<RequestForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let store = scope
        .creation_store(form.store_id.as_deref())
        .map_err(|_| rule_error("store_id", PaymentRule::Required, &labels))?;
    let draft = form.draft(&labels)?;
    let context = PaymentContext::load().await?;
    if !context.purposes.by_hand(&draft.purpose) {
        return Err(rule_error("purpose", PaymentRule::PurposeUnavailable, &labels).into());
    }
    match create(&context, &store, &draft, Some(&user.id)).await? {
        Ok(id) => {
            inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
            Ok(Redirect::to(show_url(id)?))
        }
        Err(problems) => Err(field_errors(&problems, &labels).into()),
    }
}

/// Changes request `id`.
///
/// # Errors
///
/// `404` outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn update(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<RequestForm>,
) -> laravel::Result<Redirect> {
    let row = visible(id, &scope).await?;
    let labels = translator().await?;
    let draft = form.draft(&labels)?;
    let context = PaymentContext::load().await?;
    if draft.purpose != row.purpose && !context.purposes.by_hand(&draft.purpose) {
        return Err(rule_error("purpose", PaymentRule::PurposeUnavailable, &labels).into());
    }
    if let Err(problems) = requests::update(&context, &row, &draft, Some(&user.id)).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(show_url(id)?))
}

/// Records money received ("Received", request `in`) or paid ("Paid", request `out` — needs settle-out).
///
/// # Errors
///
/// `404` outside the administrator's stores; `403` paying out without permission; field errors.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn record(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<ManualForm>,
) -> laravel::Result<Redirect> {
    let row = visible(id, &scope).await?;
    if row.direction == Direction::Out.as_str() {
        require_settle_out(&user, id, "record_manual").await?;
    }
    let labels = translator().await?;
    let paid_at =
        instant(form.paid_at.as_deref()).map_err(|()| rule_error("paid_at", PaymentRule::InvalidDate, &labels))?;
    let entry = ManualEntry {
        amount: form.amount.clone(),
        reference: form.reference.clone().unwrap_or_default(),
        paid_at,
        note: form.note.clone().unwrap_or_default(),
    };
    let context = PaymentContext::load().await?;
    if let Err(problems) = record_manual(&context, &row, &entry, &user.id).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.payment_request.recorded", &[]))?;
    Ok(Redirect::to(show_url(id)?))
}

/// Cancels request `id` (only while it holds no money).
///
/// # Errors
///
/// `404` outside the administrator's stores; field error when money moved.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn cancel_request(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
) -> laravel::Result<Redirect> {
    let row = visible(id, &scope).await?;
    let labels = translator().await?;
    if let Err(rule) = cancel(&row, Some(&user.id)).await? {
        return Err(rule_error("cancel", rule, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.payment_request.cancelled", &[]))?;
    Ok(Redirect::to(show_url(id)?))
}

/// Issues (or re-issues) the payment link of request `id`.
///
/// # Errors
///
/// `404` outside the administrator's stores; field error when the request cannot be paid.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-link
pub async fn link(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
) -> laravel::Result<Redirect> {
    let row = visible(id, &scope).await?;
    let labels = translator().await?;
    let context = PaymentContext::load().await?;
    let cipher = laravel::resolve::<LinkCipher>().await?;
    if let Err(rule) = issue_link(&context, &cipher, &row, &user.id).await? {
        return Err(rule_error("link", rule, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.payment_request.link_issued", &[]))?;
    Ok(Redirect::to(show_url(id)?))
}

/// Refunds part of a collection of request `id` through its gateway (needs settle-out).
///
/// # Errors
///
/// `404` outside the administrator's stores; `403` without permission; field errors.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub async fn refund(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<RefundForm>,
) -> laravel::Result<Redirect> {
    let row = visible(id, &scope).await?;
    require_settle_out(&user, id, "refund_via_gateway").await?;
    let labels = translator().await?;
    let context = PaymentContext::load().await?;
    if let Err(problems) = refund_via_gateway(&context, &row, form.movement_id, &form.refund_amount, &user.id).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.payment_request.refunded", &[]))?;
    Ok(Redirect::to(show_url(id)?))
}

/// Refunds a source payment for request `id` (needs settle-out).
///
/// # Errors
///
/// `404` outside the administrator's stores; `403` without permission; field errors.
///
/// AI-DLC: unit payment-request · story US-payment-request-refund-source
pub async fn source_refund(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<SourceRefundForm>,
) -> laravel::Result<Redirect> {
    let row = visible(id, &scope).await?;
    require_settle_out(&user, id, "refund_from_source").await?;
    let labels = translator().await?;
    let context = PaymentContext::load().await?;
    let done = refund_from_source(
        &context,
        &row,
        &form.gateway,
        &form.gateway_ref,
        &form.source_amount,
        &user.id,
    )
    .await?;
    if let Err(problems) = done {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.payment_request.refunded", &[]))?;
    Ok(Redirect::to(show_url(id)?))
}
