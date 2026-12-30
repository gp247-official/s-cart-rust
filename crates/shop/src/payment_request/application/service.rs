//! Creating, changing and cancelling payment requests (S-Cart PHP `PaymentRequestService::create`, `update`,
//! `cancel`), with the purpose owner asked before anything is saved.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-generic-money-request
// @aidlc-story US-payment-request-owner-validation
// @aidlc-adr ADR-payment-request-purpose-registry

use std::sync::Arc;

use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::application::active::{ActiveExtensions, ActiveSnapshot};
use laravel::container::Inject;
use laravel::db;

use super::currency::catalog;
use super::gateways::Gateways;
use super::guard::{Panicked, guarded};
use super::purposes::PurposeRegistry;
use super::records::{RequestRow, holds_money, lock_request, now};
use crate::payment_request::contract::RequestToCheck;
use crate::payment_request::domain::currency::{DEFAULT_PRECISION, normalize_code};
use crate::payment_request::domain::rules::{
    PaymentRule, Problem, RequestDraft, ReviewedRequest, check_cancel, check_locked, review_draft,
};

/// A result refused field by field (nothing was written).
pub type Outcome<T> = Result<T, Vec<Problem>>;

/// What the services of the Unit read: purposes, gateways and the extensions running now.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
#[derive(Clone)]
pub struct PaymentContext {
    /// Purposes.
    pub purposes: Inject<PurposeRegistry>,
    /// Gateways.
    pub gateways: Inject<Gateways>,
    /// Extensions running now.
    pub snapshot: Arc<ActiveSnapshot>,
}

impl PaymentContext {
    /// The context with the current extension snapshot.
    ///
    /// # Errors
    ///
    /// When the shop provider did not register the Unit (programming error).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub async fn load() -> laravel::Result<Self> {
        let snapshot = laravel::resolve::<ActiveExtensions>().await?.current().await;
        Self::with_snapshot(snapshot).await
    }

    /// The context with a given snapshot (tests and previews of another state).
    ///
    /// # Errors
    ///
    /// When the shop provider did not register the Unit (programming error).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub async fn with_snapshot(snapshot: Arc<ActiveSnapshot>) -> laravel::Result<Self> {
        Ok(Self {
            purposes: laravel::resolve::<PurposeRegistry>().await?,
            gateways: laravel::resolve::<Gateways>().await?,
            snapshot,
        })
    }
}

/// The store of `row` (root for a malformed id).
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn store_of(row: &RequestRow) -> StoreId {
    StoreId::parse(&row.store_id).unwrap_or_else(|_| StoreId::root())
}

/// Asks the purpose owner about `request`; a panic refuses with the generic text.
async fn ask_owner(context: &PaymentContext, request: &RequestToCheck) -> Result<(), Problem> {
    let Some(purpose) = context.purposes.purpose(&request.purpose) else {
        return Ok(());
    };
    match guarded(purpose.validate_request(request)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(rejected)) => Err(Problem::owner(rejected.field.unwrap_or("amount"), rejected.message)),
        Err(Panicked) => {
            tracing::error!(purpose = %request.purpose, "payment purpose owner panicked while checking a request");
            Err(Problem::new("amount", PaymentRule::OwnerRefused))
        }
    }
}

/// The check a purpose owner receives.
fn to_check(id: Option<i64>, store: &StoreId, reviewed: &ReviewedRequest) -> RequestToCheck {
    RequestToCheck {
        id,
        store_id: store.as_str().to_string(),
        direction: reviewed.direction,
        purpose: reviewed.purpose.clone(),
        amount: reviewed.amount.clone(),
        currency: reviewed.currency.clone(),
        subject_type: reviewed.subject_type.clone(),
        subject_id: reviewed.subject_id.clone(),
    }
}

/// Creates a request of `store` written by administrator `created_by`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn create(
    context: &PaymentContext,
    store: &StoreId,
    draft: &RequestDraft,
    created_by: Option<&str>,
) -> laravel::Result<Outcome<i64>> {
    let currencies = catalog().await?;
    let terms = context
        .purposes
        .terms(draft.purpose.trim(), store, &context.snapshot)
        .await;
    let reviewed = match review_draft(draft, terms.as_ref(), &currencies, true, now()) {
        Ok(reviewed) => reviewed,
        Err(problems) => return Ok(Err(problems)),
    };
    if let Err(problem) = ask_owner(context, &to_check(None, store, &reviewed)).await {
        return Ok(Err(vec![problem]));
    }
    let r = &reviewed;
    let (direction, store_id, created_by, at) = (r.direction.as_str(), store.as_str(), created_by, now());
    // WHY a transaction: on its own, the insert is sent again when the connection is lost, and one stored just before
    // would leave two requests for the same money.
    let id = db::transaction(async |_| {
        db::query!(
            "INSERT INTO gp247_payment_request (direction, amount, currency, settled_amount, status, purpose, subject_type,
                 subject_id, party_name, party_email, party_phone, description, store_id, expires_at, created_by, created_at,
                 updated_at)
             VALUES ({direction}, {r.amount}, {r.currency}, 0, 'open', {r.purpose}, {r.subject_type}, {r.subject_id},
                 {r.party_name}, {r.party_email}, {r.party_phone}, {r.description}, {store_id}, {r.expires_at}, {created_by},
                 {at}, {at})
             RETURNING id"
        )
        .insert_returning_id()
        .await
    })
    .await?
    .ok_or_else(|| laravel::Error::msg("the payment request was not inserted"))?;
    tracing::info!(action = "admin.payment_request.create", request = id, store = store_id, admin = ?created_by,
        direction, amount = %r.amount, currency = %r.currency, purpose = %r.purpose, "payment request created");
    Ok(Ok(id))
}

/// Changes request `row`; direction, amount, currency, purpose and subject are locked once money has moved.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn update(
    context: &PaymentContext,
    row: &RequestRow,
    draft: &RequestDraft,
    admin: Option<&str>,
) -> laravel::Result<Outcome<()>> {
    let store = store_of(row);
    let mut currencies = catalog().await?;
    // WHY: a currency the shop stopped listing still belongs to this request; only a change of currency is checked.
    if normalize_code(&draft.currency) == row.currency && !currencies.accepts(&row.currency) {
        currencies = currencies.with_code(&row.currency, DEFAULT_PRECISION);
    }
    let terms = context
        .purposes
        .terms(draft.purpose.trim(), &store, &context.snapshot)
        .await;
    let reviewed = match review_draft(draft, terms.as_ref(), &currencies, false, now()) {
        Ok(reviewed) => reviewed,
        Err(problems) => return Ok(Err(problems)),
    };
    // WHY not once it holds money: what the owner checks is locked then (below), and it would refuse the amount, because the
    // order owes less since the money came.
    if !holds_money(row.id).await?
        && let Err(problem) = ask_owner(context, &to_check(Some(row.id), &store, &reviewed)).await
    {
        return Ok(Err(vec![problem]));
    }
    let r = &reviewed;
    let (id, direction) = (row.id, r.direction.as_str());
    let subject_type = r.subject_type.as_ref().filter(|_| r.subject_id.is_some());
    // WHY under the row lock: money recorded between the check and the write must keep direction, amount and
    // currency locked (the movement seam takes the same lock).
    let saved = db::transaction(async |_| {
        let Some(current) = lock_request(id).await? else {
            return Ok(Err(vec![Problem::new("id", PaymentRule::NotPayable)]));
        };
        if let Err(problem) = check_locked(&current.to_domain(), r, holds_money(id).await?) {
            return Ok(Err(vec![problem]));
        }
        let at = now();
        db::query!(
            "UPDATE gp247_payment_request SET direction = {direction}, amount = {r.amount}, currency = {r.currency},
                 purpose = {r.purpose}, subject_type = {subject_type}, subject_id = {r.subject_id},
                 party_name = {r.party_name}, party_email = {r.party_email}, party_phone = {r.party_phone},
                 description = {r.description}, expires_at = {r.expires_at}, updated_at = {at}
             WHERE id = {id}"
        )
        .update()
        .await?;
        Ok(Ok(()))
    })
    .await?;
    if saved.is_ok() {
        tracing::info!(action = "admin.payment_request.update", request = id, admin = ?admin, "payment request changed");
    }
    Ok(saved)
}

/// Cancels request `row` when it holds no money (already cancelled: nothing changes).
///
/// # Errors
///
/// Outer: database failures. Inner: [`PaymentRule::HoldsMoney`].
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn cancel(row: &RequestRow, admin: Option<&str>) -> laravel::Result<Result<(), PaymentRule>> {
    if let Err(rule) = check_cancel(holds_money(row.id).await?) {
        return Ok(Err(rule));
    }
    let (id, at) = (row.id, now());
    // WHY both conditions: money recorded between the check and this write keeps the request. When this write waited for
    // the one recording it, only the request's own columns are read again; its new movement is not seen.
    let changed = db::query!(
        "UPDATE gp247_payment_request SET status = 'cancelled', cancelled_at = {at}, cancelled_by = {admin},
             updated_at = {at}
         WHERE id = {id} AND status = 'open' AND settled_amount = 0
           AND NOT EXISTS (SELECT 1 FROM gp247_payment_movement m WHERE m.request_id = {id})"
    )
    .update()
    .await?;
    if changed == 0 && holds_money(row.id).await? {
        return Ok(Err(PaymentRule::HoldsMoney));
    }
    tracing::info!(action = "admin.payment_request.cancel", request = id, admin = ?admin, "payment request cancelled");
    Ok(Ok(()))
}
