//! Rows of `gp247_payment_request` / `gp247_payment_movement` and their reads, scoped to the stores an administrator
//! may see.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-generic-money-request
// @aidlc-story US-payment-request-movement-ledger
// @aidlc-adr ADR-payment-request-movement-seam

use laravel::db::{self, col};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::payment_request::domain::model::{Direction, MovementType, PaymentMovement, PaymentRequest, RequestStatus};

/// Table of requests.
pub const REQUESTS: &str = "gp247_payment_request";
/// Table of movements.
pub const MOVEMENTS: &str = "gp247_payment_movement";

/// A stored request.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct RequestRow {
    /// Id.
    pub id: i64,
    /// `in` / `out`.
    pub direction: String,
    /// Amount.
    pub amount: Decimal,
    /// Currency.
    pub currency: String,
    /// Settled so far.
    pub settled_amount: Decimal,
    /// Stored status.
    pub status: String,
    /// Purpose key.
    pub purpose: String,
    /// Subject type.
    pub subject_type: Option<String>,
    /// Subject id.
    pub subject_id: Option<String>,
    /// Party name.
    pub party_name: Option<String>,
    /// Party e-mail.
    pub party_email: Option<String>,
    /// Party phone.
    pub party_phone: Option<String>,
    /// Description.
    pub description: Option<String>,
    /// Store.
    pub store_id: String,
    /// Gateway key.
    pub gateway: Option<String>,
    /// Reference of the last gateway session.
    pub gateway_ref: Option<String>,
    /// SHA-256 of the link token.
    #[serde(skip)]
    pub public_token_hash: Option<String>,
    /// Encrypted link token.
    #[serde(skip)]
    pub public_token_enc: Option<String>,
    /// Due time.
    pub expires_at: Option<Timestamp>,
    /// Creator (admin id).
    pub created_by: Option<String>,
    /// Who cancelled.
    pub cancelled_by: Option<String>,
    /// When cancelled.
    pub cancelled_at: Option<Timestamp>,
    /// Free JSON of plugins.
    #[serde(skip)]
    pub metadata: Option<String>,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
}

impl RequestRow {
    /// The request as the rules see it.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn to_domain(&self) -> PaymentRequest {
        PaymentRequest {
            id: self.id,
            direction: Direction::parse(&self.direction).unwrap_or(Direction::In),
            amount: self.amount.clone(),
            currency: self.currency.clone(),
            settled_amount: self.settled_amount.clone(),
            status: RequestStatus::parse(&self.status),
            purpose: self.purpose.clone(),
            subject_type: self.subject_type.clone(),
            subject_id: self.subject_id.clone(),
            store_id: self.store_id.clone(),
            gateway: self.gateway.clone(),
            gateway_ref: self.gateway_ref.clone(),
            expires_at: self.expires_at,
            cancelled_at: self.cancelled_at,
        }
    }
}

/// A stored movement.
///
/// AI-DLC: unit payment-request · story US-payment-request-movement-ledger
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct MovementRow {
    /// Id.
    pub id: i64,
    /// Request.
    pub request_id: i64,
    /// `collect` / `payout` / `refund`.
    #[db(rename = "type")]
    #[serde(rename = "type")]
    pub kind: String,
    /// Amount.
    pub amount: Decimal,
    /// Currency.
    pub currency: String,
    /// Gateway key.
    pub gateway: String,
    /// Gateway reference.
    pub gateway_ref: Option<String>,
    /// `gateway` / `manual`.
    pub method: String,
    /// Free reference.
    pub reference: Option<String>,
    /// When the money moved.
    pub paid_at: Option<Timestamp>,
    /// Who recorded it.
    pub admin_id: Option<String>,
    /// Note.
    pub note: Option<String>,
    /// JSON metadata (`refund_of`, `confirmed`, `source_ref`, `pending`).
    #[serde(skip)]
    pub metadata: Option<String>,
}

impl MovementRow {
    /// Metadata as a JSON object (empty when missing or unreadable).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn metadata_map(&self) -> Map<String, Value> {
        parse_metadata(self.metadata.as_deref())
    }

    /// The movement as the rules see it.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn to_domain(&self) -> PaymentMovement {
        PaymentMovement {
            id: self.id,
            request_id: self.request_id,
            kind: MovementType::parse(&self.kind).unwrap_or(MovementType::Collect),
            amount: self.amount.clone(),
            gateway: self.gateway.clone(),
            gateway_ref: self.gateway_ref.clone(),
            refund_of: self.metadata_map().get("refund_of").and_then(Value::as_i64),
            paid_at: self.paid_at,
            admin_id: self.admin_id.clone(),
        }
    }
}

/// `text` as a JSON object; anything else reads as empty.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn parse_metadata(text: Option<&str>) -> Map<String, Value> {
    text.and_then(|t| serde_json::from_str::<Value>(t).ok())
        .and_then(|v| match v {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default()
}

/// Columns read for a request.
const REQUEST_COLUMNS: [&str; 25] = [
    "id",
    "direction",
    "amount",
    "currency",
    "settled_amount",
    "status",
    "purpose",
    "subject_type",
    "subject_id",
    "party_name",
    "party_email",
    "party_phone",
    "description",
    "store_id",
    "gateway",
    "gateway_ref",
    "public_token_hash",
    "public_token_enc",
    "expires_at",
    "created_by",
    "cancelled_by",
    "cancelled_at",
    "metadata",
    "created_at",
    "updated_at",
];

/// Requests readable by an administrator of `store` (`None`: every store).
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn requests(store: Option<&str>) -> db::Builder {
    db::table(REQUESTS)
        .select(REQUEST_COLUMNS)
        .filter(col("store_id").eq_if_some(store.map(str::to_string)))
}

/// Request `id`, when it belongs to `store` (`None`: any store).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn find_request(id: i64, store: Option<&str>) -> laravel::Result<Option<RequestRow>> {
    requests(store).filter(col("id").eq(id)).first::<RequestRow>().await
}

/// Request `id` locked for the rest of the open transaction.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn lock_request(id: i64) -> laravel::Result<Option<RequestRow>> {
    requests(None)
        .filter(col("id").eq(id))
        .lock_for_update()
        .first::<RequestRow>()
        .await
}

/// The request whose link token hashes to `hash`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn find_by_token_hash(hash: &str) -> laravel::Result<Option<RequestRow>> {
    requests(None)
        .filter(col("public_token_hash").eq(hash.to_string()))
        .first::<RequestRow>()
        .await
}

/// Columns read for a movement.
const MOVEMENT_COLUMNS: [&str; 13] = [
    "id",
    "request_id",
    "type",
    "amount",
    "currency",
    "gateway",
    "gateway_ref",
    "method",
    "reference",
    "paid_at",
    "admin_id",
    "note",
    "metadata",
];

/// Movements of request `id`, oldest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn movements_of(id: i64) -> laravel::Result<Vec<MovementRow>> {
    db::table(MOVEMENTS)
        .select(MOVEMENT_COLUMNS)
        .filter(col("request_id").eq(id))
        .order_by("paid_at")
        .order_by("id")
        .get()
        .await
}

/// Movement `id`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn movement_by_id(id: i64) -> laravel::Result<Option<MovementRow>> {
    db::table(MOVEMENTS)
        .select(MOVEMENT_COLUMNS)
        .filter(col("id").eq(id))
        .first::<MovementRow>()
        .await
}

/// The movement with gateway reference `gateway_ref`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn movement_by_ref(gateway_ref: &str) -> laravel::Result<Option<MovementRow>> {
    db::table(MOVEMENTS)
        .select(MOVEMENT_COLUMNS)
        .filter(col("gateway_ref").eq(gateway_ref.to_string()))
        .first::<MovementRow>()
        .await
}

/// What is left of the payment `gateway_ref` after everything given back of it, by whichever request; `None` when no request
/// collected it.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-refund-source
pub async fn left_of_payment(gateway_ref: &str) -> laravel::Result<Option<Decimal>> {
    let Some(paid) = movement_by_ref(gateway_ref)
        .await?
        .filter(|m| m.kind == MovementType::Collect.as_str())
    else {
        return Ok(None);
    };
    let request_id = paid.request_id;
    // WHY the text is searched first: the metadata is a JSON text; what really names the payment is decided below. It is searched
    // for the reference as JSON writes it, quotes and backslashes escaped.
    let written = Value::from(gateway_ref).to_string();
    let given: Vec<MovementRow> = db::table(MOVEMENTS)
        .select(MOVEMENT_COLUMNS)
        .filter(col("type").is_in([MovementType::Refund.as_str(), MovementType::Payout.as_str()]))
        .filter(db::raw!(
            "(request_id = {request_id} OR position({written}::text in COALESCE(metadata, '')) > 0)"
        ))
        .get()
        .await?;
    let given: Decimal = given
        .iter()
        .filter(|m| {
            let named = m.metadata_map();
            named.get("refund_of").and_then(Value::as_i64) == Some(paid.id)
                || named.get("source_ref").and_then(Value::as_str) == Some(gateway_ref)
        })
        .map(|m| m.amount.clone())
        .sum();
    Ok(Some((paid.amount - given).max(Decimal::from(0))))
}

/// The collection of request `request_id` made by `gateway` with reference `gateway_ref`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn gateway_collect(
    request_id: i64,
    gateway: &str,
    gateway_ref: &str,
) -> laravel::Result<Option<MovementRow>> {
    db::table(MOVEMENTS)
        .select(MOVEMENT_COLUMNS)
        .filter(
            col("request_id").eq(request_id)
                & col("gateway").eq(gateway.to_string())
                & col("gateway_ref").eq(gateway_ref.to_string())
                & col("type").eq("collect"),
        )
        .first::<MovementRow>()
        .await
}

/// Whether request `id` holds any movement.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn holds_money(id: i64) -> laravel::Result<bool> {
    Ok(db::table(MOVEMENTS).filter(col("request_id").eq(id)).count().await? > 0)
}

/// The current instant (the framework clock, so tests can move it).
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn now() -> Timestamp {
    laravel::now().timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_reads_only_json_objects() {
        assert_eq!(
            parse_metadata(Some(r#"{"refund_of": 4}"#)).get("refund_of"),
            Some(&Value::from(4))
        );
        assert!(parse_metadata(Some("[1]")).is_empty());
        assert!(parse_metadata(Some("not json")).is_empty());
        assert!(parse_metadata(None).is_empty());
    }
}
