//! Sending events to webhooks. What a webhook is owed is written with the event; a job sends it at once, and a task every minute
//! sends again what failed or was left behind. Whoever sends a delivery claims it first, so it is not sent twice at a time.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-webhook-delivery

use hmac::{Hmac, KeyInit, Mac};
use laravel::db;
use laravel::http::client::reqwest::Method;
use laravel::http::client::{Client, Error};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use super::clock::stamp;
use super::events;
use super::webhooks::{checked_address, secret_of};
use crate::api_sync::domain::delivery_rules::{DISABLE_AFTER, MAX_TRIES, minutes_after};
use crate::plugin_manager::application::service_client::guarded_http;
use crate::plugin_manager::application::service_signature::hex;
use crate::plugin_manager::domain::network_policy::Reach;
use crate::system_cli::domain::health::{HealthLevel, HealthReport};
use crate::system_cli::{CheckFuture, HealthCheck};

/// Name the messages are sent under.
const AGENT: &str = "GP247-Webhook/1.0";
/// Header with the id of the event.
pub const HEADER_EVENT_ID: &str = "X-GP247-Event-Id";
/// Header with the kind of the event.
pub const HEADER_EVENT_TYPE: &str = "X-GP247-Event-Type";
/// Header with the time and the signature.
pub const HEADER_SIGNATURE: &str = "X-GP247-Signature";
/// Seconds a receiver has to answer.
const ANSWER_SECONDS: i64 = 10;
/// Deliveries handed to the queue at a time.
const DUE_BATCH: i64 = 500;

/// Writes what the webhooks that want events of `kind` are owed for event `event`; returns the deliveries. Call it in the
/// transaction that writes the event.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-delivery
pub async fn owe(event: i64, kind: &str) -> laravel::Result<Vec<i64>> {
    let now = stamp();
    let owed = db::query!(
        "INSERT INTO gp247_api_webhook_delivery (webhook_id, event_id, attempts, status, next_attempt_at, created_at, updated_at)
         SELECT id, {event}, 0, 'pending', {now}, {now}, {now} FROM gp247_api_webhook
         WHERE status = 1 AND jsonb_exists(event_types::jsonb, {kind}::text) ORDER BY id
         RETURNING id"
    )
    .insert_returning_all_as::<(i64,)>()
    .await?;
    Ok(owed.into_iter().map(|(id,)| id).collect())
}

/// Hands `deliveries` to the queue. One that cannot be handed over is sent by the next run of [`send_due`].
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-delivery
pub async fn send_soon(deliveries: Vec<i64>) {
    for delivery in deliveries {
        if let Err(error) = (DeliverWebhook { delivery }).dispatch().await {
            laravel::report(error.context("a webhook delivery waits for the next run"));
            return;
        }
    }
}

/// Hands what is due to the queue and gives up on final tries nobody finished; returns how many were handed over. Runs every
/// minute, and when a webhook is turned on again.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-delivery
pub async fn send_due() -> laravel::Result<usize> {
    let now = stamp();
    db::query!(
        "UPDATE gp247_api_webhook_delivery SET status = 'failed', next_attempt_at = NULL, updated_at = {now},
                last_error = COALESCE(last_error, 'no_answer')
         WHERE status = 'pending' AND attempts >= {MAX_TRIES} AND next_attempt_at <= {now}"
    )
    .update()
    .await?;
    let due = db::query!(
        "SELECT d.id FROM gp247_api_webhook_delivery d JOIN gp247_api_webhook w ON w.id = d.webhook_id AND w.status = 1
         WHERE d.status = 'pending' AND d.next_attempt_at <= {now} ORDER BY d.next_attempt_at, d.id LIMIT {DUE_BATCH}"
    )
    .select_as::<(i64,)>()
    .await?;
    let count = due.len();
    send_soon(due.into_iter().map(|(id,)| id).collect()).await;
    Ok(count)
}

/// Minutes a delivery may be overdue before its sending is taken to have stopped.
const OVERDUE_MINUTES: i64 = 15;

/// `api_webhooks`: whether what webhooks are owed is being sent.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-delivery
pub struct WebhookQueueCheck;

impl HealthCheck for WebhookQueueCheck {
    fn name(&self) -> &'static str {
        "api_webhooks"
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let limit = stamp().saturating_sub(OVERDUE_MINUTES.minutes());
            let waiting = db::query!(
                "SELECT EXISTS (SELECT 1 FROM gp247_api_webhook_delivery d
                                JOIN gp247_api_webhook w ON w.id = d.webhook_id AND w.status = 1
                                WHERE d.status = 'pending' AND d.next_attempt_at < {limit})"
            )
            .scalar::<bool>()
            .await?;
            Ok(if waiting.unwrap_or(false) {
                HealthReport::new(
                    HealthLevel::Warning,
                    "webhook deliveries are waiting: check that the scheduler runs and that the worker was started with \
                     queue:work --queue=default,webhooks",
                )
            } else {
                HealthReport::new(HealthLevel::Ok, "webhook deliveries are sent on time")
            })
        })
    }
}

/// One try of one delivery.
#[derive(Debug, Clone, Serialize, Deserialize, Queueable)]
pub struct DeliverWebhook {
    /// Id of the delivery.
    pub delivery: i64,
}

// WHY a queue of its own: a slow receiver holds a worker for seconds, and the mails of the shop must not wait behind it. The
// worker is told to look at it last. WHY one try: the delivery keeps its own schedule of tries, which the owner sees. WHY unique: while the worker is behind, the
// task of every minute would queue the same delivery again and again.
#[job(name = "core.api.webhook_delivery", queue = "webhooks", tries = 1, unique_for = 10.minutes())]
impl DeliverWebhook {
    fn unique_id(&self) -> i64 {
        self.delivery
    }

    async fn handle(self) -> laravel::Result<()> {
        deliver(self.delivery).await
    }
}

/// A delivery somebody claimed.
#[derive(Debug, db::FromRow)]
struct Claimed {
    webhook_id: i64,
    event_id: i64,
    attempts: i16,
    url: String,
}

/// Claims delivery `id` for its next try; `None` when it is not due, is being sent, or its webhook is off.
async fn claim(id: i64) -> laravel::Result<Option<Claimed>> {
    let now = stamp();
    let waits = (1..=MAX_TRIES)
        .map(|attempt| minutes_after(attempt).to_string())
        .collect::<Vec<_>>()
        .join(",");
    db::query!(
        "UPDATE gp247_api_webhook_delivery d
         SET attempts = d.attempts + 1, updated_at = {now},
             next_attempt_at = {now}::timestamp + make_interval(mins => split_part({waits}::text, ',', d.attempts + 1)::int)
         FROM gp247_api_webhook w
         WHERE d.id = {id} AND d.status = 'pending' AND d.next_attempt_at <= {now} AND d.attempts < {MAX_TRIES}
           AND w.id = d.webhook_id AND w.status = 1
         RETURNING d.webhook_id, d.event_id, d.attempts, w.url"
    )
    .update_returning_as::<Claimed>()
    .await
}

/// How a try ended.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Outcome {
    /// Status the receiver answered with.
    status: Option<u16>,
    /// Why it failed; none when it was delivered.
    error: Option<String>,
}

impl Outcome {
    /// A try that got no answer.
    fn failed(error: &str) -> Self {
        Self {
            status: None,
            error: Some(error.to_owned()),
        }
    }

    /// A try answered with `status`.
    fn answered(status: u16) -> Self {
        Self {
            status: Some(status),
            error: (!(200..300).contains(&status)).then(|| format!("http_{status}")),
        }
    }
}

/// Sends delivery `id` once, when it is due, and writes down how it went.
///
/// # Errors
///
/// Database failures: the delivery stays claimed and is tried again on its schedule.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-delivery
pub async fn deliver(id: i64) -> laravel::Result<()> {
    let Some(claimed) = claim(id).await? else { return Ok(()) };
    let now = stamp();
    let Some(event) = events::find(claimed.event_id).await? else {
        // The event is past the days it is kept: there is nothing left to send, and the receiver is not to blame.
        db::query!(
            "UPDATE gp247_api_webhook_delivery SET status = 'failed', next_attempt_at = NULL, last_error = 'gone', updated_at = {now}
             WHERE id = {id}"
        )
        .update()
        .await?;
        return Ok(());
    };
    let outcome = match secret_of(claimed.webhook_id).await {
        Ok(secret) => {
            let sender = laravel::resolve::<WebhookSender>().await?;
            sender.send(&claimed.url, &secret, &event).await
        }
        Err(error) => {
            tracing::error!(webhook = claimed.webhook_id, %error, "the key of a webhook cannot be read");
            Outcome::failed("secret_unreadable")
        }
    };
    settle(id, &claimed, &outcome).await
}

/// Writes down how a try ended, and counts it for the webhook.
async fn settle(id: i64, claimed: &Claimed, outcome: &Outcome) -> laravel::Result<()> {
    let (now, webhook) = (stamp(), claimed.webhook_id);
    let status = if outcome.error.is_none() {
        "delivered"
    } else if claimed.attempts >= MAX_TRIES {
        "failed"
    } else {
        "pending"
    };
    let code = outcome.status.and_then(|code| i16::try_from(code).ok());
    let error = outcome.error.as_deref();
    db::query!(
        "UPDATE gp247_api_webhook_delivery
         SET status = {status}, last_status_code = {code}, last_error = {error}, updated_at = {now},
             next_attempt_at = CASE WHEN {status}::text = 'pending' THEN next_attempt_at END
         WHERE id = {id}"
    )
    .update()
    .await?;
    if outcome.error.is_none() {
        db::query!(
            "UPDATE gp247_api_webhook SET consecutive_failures = 0 WHERE id = {webhook} AND consecutive_failures <> 0"
        )
        .update()
        .await?;
        return Ok(());
    }
    let reason = format!("too_many_failures {}", super::clock::written(now));
    let active = db::query!(
        "UPDATE gp247_api_webhook
         SET consecutive_failures = consecutive_failures + 1,
             disabled_reason = CASE WHEN status = 1 AND consecutive_failures + 1 >= {DISABLE_AFTER} THEN {reason} ELSE disabled_reason END,
             status = CASE WHEN consecutive_failures + 1 >= {DISABLE_AFTER} THEN 0 ELSE status END
         WHERE id = {webhook} AND status = 1 RETURNING status"
    )
    .update_returning_as::<(i16,)>()
    .await?;
    if active == Some((0,)) {
        tracing::warn!(webhook, "webhook switched off: too many failed deliveries in a row");
    }
    Ok(())
}

/// The signature header of `body` sent at `at` (seconds since 1970).
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-delivery
pub fn signature(secret: &str, at: i64, body: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(format!("{at}.{body}").as_bytes());
    format!("t={at},v1={}", hex(&mac.finalize().into_bytes()))
}

/// The client every webhook is sent with. It opens connections to public addresses only.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-delivery
pub struct WebhookSender(Client);

impl Default for WebhookSender {
    fn default() -> Self {
        Self(guarded_http(AGENT, Reach::Public))
    }
}

impl WebhookSender {
    /// Sends `event` to `url`, signed with `secret`. The answer is judged by its status; what else it says is not read.
    async fn send(&self, url: &str, secret: &str, event: &events::EventRow) -> Outcome {
        let Ok(url) = checked_address(url) else {
            return Outcome::failed("address_refused");
        };
        let body = event.payload().to_string();
        let limit = ANSWER_SECONDS.seconds();
        let request = self
            .0
            .request(Method::POST, url.as_str())
            // The address may hold the password of the receiver.
            .redact_url()
            .header(HEADER_EVENT_ID, event.id.to_string())
            .header(HEADER_EVENT_TYPE, &event.r#type)
            .header(
                HEADER_SIGNATURE,
                signature(secret, laravel::now().timestamp().as_second(), &body),
            )
            .timeout(limit)
            .total_timeout(limit)
            .body(body, "application/json");
        let answer = laravel::task::timeout(limit, request.stream()).await;
        match answer {
            Ok(Ok(answer)) => Outcome::answered(answer.status().as_u16()),
            Ok(Err(Error::Status(answer))) => Outcome::answered(answer.status().as_u16()),
            Ok(Err(_)) | Err(_) => Outcome::failed("no_answer"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_is_the_one_s_cart_php_makes() {
        // php: hash_hmac('sha256', '1767225600.{"id":1}', 'secret')
        assert_eq!(
            signature("secret", 1_767_225_600, r#"{"id":1}"#),
            "t=1767225600,v1=97b5e286e0787bc828806008c500155f0522c15d4e9d491274c2baaf04c4dd8e"
        );
    }

    #[test]
    fn only_a_success_is_a_delivery() {
        assert_eq!(Outcome::answered(204).error, None);
        assert_eq!(Outcome::answered(302).error.as_deref(), Some("http_302"));
        assert_eq!(Outcome::answered(500).error.as_deref(), Some("http_500"));
    }
}
