//! The single seam that records money of a request (S-Cart PHP `PaymentRequestService::recordMovement`,
//! `recordManual`): replay-safe on the gateway reference, under a row lock, the purpose owner told in the same
//! transaction.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-movement-ledger
// @aidlc-story US-payment-request-confirmed-money
// @aidlc-story US-payment-request-purpose-registry
// @aidlc-adr ADR-payment-request-movement-seam

use laravel::db;
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use serde_json::{Map, Value};

use super::currency::catalog;
use super::guard::{Panicked, guarded};
use super::records::{MovementRow, RequestRow, lock_request, movement_by_id, movement_by_ref, now};
use super::service::{Outcome, PaymentContext, store_of};
use crate::payment_request::domain::currency::round_amount;
use crate::payment_request::domain::model::{MANUAL_GATEWAY, MovementMethod, MovementType, PaymentRequest};
use crate::payment_request::domain::movement::{MovementDraft, plan_movement};
use crate::payment_request::domain::rules::{
    NOTE_MAX, PaymentRule, Problem, REFERENCE_MAX, movement_text, parse_amount,
};

/// Money to record.
///
/// AI-DLC: unit payment-request · story US-payment-request-movement-ledger
#[derive(Debug, Clone, PartialEq)]
pub struct MovementInput {
    /// Kind (`None`: the one that settles the request's direction).
    pub kind: Option<MovementType>,
    /// Positive amount in the request currency.
    pub amount: Decimal,
    /// Gateway key.
    pub gateway: String,
    /// Unique reference at the gateway.
    pub gateway_ref: Option<String>,
    /// How it was made.
    pub method: MovementMethod,
    /// Free reference (transfer number, session id).
    pub reference: Option<String>,
    /// When the money moved (`None`: now).
    pub paid_at: Option<Timestamp>,
    /// Administrator who recorded it.
    pub admin_id: Option<String>,
    /// Note.
    pub note: Option<String>,
    /// Extra metadata (`source_ref`, `pending`…).
    pub metadata: Map<String, Value>,
    /// Money a gateway reports as already moved (never for money recorded by hand).
    pub confirmed: bool,
    /// Collection a refund gives back.
    pub refund_of: Option<i64>,
}

/// What the movement does: recorded (new or replayed), or refused.
pub type Recorded = Result<MovementRow, PaymentRule>;

/// Records `input` on request `request_id`; the only writer of movements.
///
/// # Errors
///
/// Outer: database failures. Inner: the rule refusing the money (see `plan_movement`), [`PaymentRule::OwnerRefused`]
/// when the purpose owner refused or panicked (the whole write was rolled back), [`PaymentRule::ReferenceConflict`],
/// and an unknown request refused as not payable.
///
/// AI-DLC: unit payment-request · story US-payment-request-movement-ledger
pub async fn record_movement(
    context: &PaymentContext,
    request_id: i64,
    input: &MovementInput,
) -> laravel::Result<Recorded> {
    if let Some(reference) = input.gateway_ref.as_deref()
        && let Some(existing) = movement_by_ref(reference).await?
    {
        return Ok(replayed(existing, request_id, input));
    }
    let currencies = catalog().await?;
    let recorded = db::transaction(async |_| {
        let Some(row) = lock_request(request_id).await? else {
            return Ok(Err(PaymentRule::NotPayable));
        };
        let request = row.to_domain();
        let store = store_of(&row);
        let purpose = context.purposes.state(&request.purpose, &store, &context.snapshot).await;
        let draft = MovementDraft {
            kind: input.kind.unwrap_or_else(|| request.direction.settling_type()),
            amount: round_amount(&input.amount, currencies.precision(&request.currency)),
            gateway: input.gateway.clone(),
            confirmed: input.confirmed,
        };
        let plan = match plan_movement(&request, &draft, purpose, now()) {
            Ok(plan) => plan,
            Err(rule) => return Ok(Err(rule)),
        };
        if let Some(note) = &plan.reconcile {
            tracing::warn!(request = request.id, kind = draft.kind.as_str(), amount = %draft.amount,
                currency = %request.currency, note = %note, "payment request: gateway money recorded despite a mismatch");
        }
        let Some(movement_id) = insert(&request, &draft, input, plan.reconcile.as_deref()).await? else {
            // WHY: a concurrent identical write won the unique gateway reference; that row is the answer.
            let existing = match input.gateway_ref.as_deref() {
                Some(reference) => movement_by_ref(reference).await?,
                None => None,
            };
            return existing
                .map(|row| replayed(row, request_id, input))
                .ok_or_else(|| laravel::Error::msg("movement neither inserted nor found"));
        };
        let (settled, status, gateway, at) = (&plan.settled_after, plan.status_after.as_str(), &plan.gateway_after, now());
        db::query!(
            "UPDATE gp247_payment_request SET settled_amount = {settled}, status = {status},
                 gateway = COALESCE({gateway}::text, gateway), updated_at = {at}
             WHERE id = {request_id}"
        )
        .update()
        .await?;
        let movement = movement_by_id(movement_id)
            .await?
            .ok_or_else(|| laravel::Error::msg("recorded movement not found"))?;
        if plan.notify_owner {
            let updated = PaymentRequest {
                settled_amount: plan.settled_after.clone(),
                status: plan.status_after,
                gateway: plan.gateway_after.clone().or(request.gateway.clone()),
                ..request
            };
            tell_owner(context, &updated, &movement).await?;
        }
        Ok(Ok(movement))
    })
    .await;
    match recorded {
        // WHY: a refusal of the owner is an answer (nothing recorded), not a failure to retry.
        Err(error) if error.is::<OwnerRefusal>() => Ok(Err(PaymentRule::OwnerRefused)),
        other => other,
    }
}

/// The purpose owner refused or failed (the movement was rolled back); told apart from database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the purpose owner refused the movement")]
pub struct OwnerRefusal;

/// The answer to money whose gateway reference is already recorded: the same money again (same gateway and request)
/// is a replay; anything else is a reference clash, refused and logged — never reported as recorded.
fn replayed(existing: MovementRow, request_id: i64, input: &MovementInput) -> Recorded {
    if existing.gateway == input.gateway && existing.request_id == request_id {
        return Ok(existing);
    }
    tracing::error!(request = request_id, gateway = %input.gateway, other_request = existing.request_id,
        other_gateway = %existing.gateway, "payment gateway reference already used by other money; nothing recorded");
    Err(PaymentRule::ReferenceConflict)
}

/// Inserts the movement unless its gateway reference exists; `None` when it did.
async fn insert(
    request: &PaymentRequest,
    draft: &MovementDraft,
    input: &MovementInput,
    reconcile: Option<&str>,
) -> laravel::Result<Option<i64>> {
    let mut metadata = input.metadata.clone();
    if input.confirmed {
        metadata.insert("confirmed".into(), Value::Bool(true));
    }
    if let Some(original) = input.refund_of {
        metadata.insert("refund_of".into(), Value::from(original));
    }
    let metadata = (!metadata.is_empty()).then(|| Value::Object(metadata).to_string());
    let note = match (input.note.as_deref(), reconcile) {
        (Some(note), Some(extra)) => Some(format!("{note} — {extra}")),
        (Some(note), None) => Some(note.to_string()),
        (None, extra) => extra.map(str::to_string),
    };
    let (kind, method, at) = (draft.kind.as_str(), input.method.as_str(), now());
    let paid_at = input.paid_at.unwrap_or(at);
    let (request_id, currency, gateway, gateway_ref) =
        (request.id, &request.currency, &draft.gateway, &input.gateway_ref);
    db::query!(
        "INSERT INTO gp247_payment_movement (request_id, type, amount, currency, gateway, gateway_ref, method, reference,
             paid_at, admin_id, note, metadata, created_at, updated_at)
         VALUES ({request_id}, {kind}, {draft.amount}, {currency}, {gateway}, {gateway_ref}, {method}, {input.reference},
             {paid_at}, {input.admin_id}, {note}, {metadata}, {at}, {at})
         ON CONFLICT (gateway_ref) DO NOTHING
         RETURNING id"
    )
    .insert_returning_id()
    .await
}

/// Tells the purpose owner; an error or a panic rolls the movement back. A database failure inside the owner (a broken
/// deadlock, a lost connection) is passed on as it is: confirmed money must be tried again, not taken as refused.
async fn tell_owner(context: &PaymentContext, request: &PaymentRequest, movement: &MovementRow) -> laravel::Result<()> {
    let Some(purpose) = context.purposes.purpose(&request.purpose) else {
        return Ok(());
    };
    let domain = movement.to_domain();
    let told = if domain.kind == MovementType::Refund {
        guarded(purpose.on_reversed(request, &domain)).await
    } else {
        guarded(purpose.on_settled(request, &domain)).await
    };
    match told {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) if error.is::<db::DatabaseError>() => {
            tracing::error!(%error, purpose = %request.purpose, request = request.id,
                "the database failed while a payment purpose owner recorded a movement; nothing was recorded");
            Err(error)
        }
        Ok(Err(error)) => {
            tracing::error!(%error, purpose = %request.purpose, request = request.id,
                "payment purpose owner refused a movement; nothing was recorded");
            Err(OwnerRefusal.into())
        }
        Err(Panicked) => {
            tracing::error!(purpose = %request.purpose, request = request.id,
                "payment purpose owner panicked; nothing was recorded");
            Err(OwnerRefusal.into())
        }
    }
}

/// Money recorded by hand, as the form submits it.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManualEntry {
    /// Amount as typed.
    pub amount: String,
    /// Free reference.
    pub reference: String,
    /// When it moved (`None`: now).
    pub paid_at: Option<Timestamp>,
    /// Note.
    pub note: String,
}

/// Records money received or paid by hand on `row` ("Received" / "Paid"); never confirmed, so every check of the
/// request applies.
///
/// # Errors
///
/// Outer: database failures. Inner: the refused fields (`amount`, `reference`, `note`).
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn record_manual(
    context: &PaymentContext,
    row: &RequestRow,
    entry: &ManualEntry,
    admin: &str,
) -> laravel::Result<Outcome<MovementRow>> {
    let precision = catalog().await?.precision(&row.currency);
    let mut problems = Vec::new();
    let amount = parse_amount(&entry.amount, precision)
        .map_err(|rule| problems.push(Problem::new("amount", rule)))
        .ok();
    let reference = movement_text(&entry.reference, REFERENCE_MAX)
        .map_err(|rule| problems.push(Problem::new("reference", rule)))
        .ok()
        .flatten();
    let note = movement_text(&entry.note, NOTE_MAX)
        .map_err(|rule| problems.push(Problem::new("note", rule)))
        .ok()
        .flatten();
    let Some(amount) = amount.filter(|_| problems.is_empty()) else {
        return Ok(Err(problems));
    };
    // WHY the kind from the row read here: settle-out was checked against this direction (see `plan_movement`).
    let direction = row.to_domain().direction;
    let input = MovementInput {
        kind: Some(direction.settling_type()),
        amount,
        gateway: MANUAL_GATEWAY.to_string(),
        gateway_ref: None,
        method: MovementMethod::Manual,
        reference,
        paid_at: entry.paid_at,
        admin_id: Some(admin.to_string()),
        note,
        metadata: Map::new(),
        confirmed: false,
        refund_of: None,
    };
    let recorded = record_movement(context, row.id, &input).await?;
    if let Ok(movement) = &recorded {
        tracing::info!(action = "admin.payment_request.record_manual", request = row.id, movement = movement.id, admin,
            amount = %movement.amount, currency = %movement.currency, "money recorded by hand");
    }
    Ok(recorded.map_err(|rule| vec![Problem::new("amount", rule)]))
}
