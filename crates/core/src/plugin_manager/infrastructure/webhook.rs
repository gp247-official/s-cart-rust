//! `POST /ext/{key}/webhook`: an external service calls the core back. Public (no session, no CSRF), so every
//! message must carry a fresh `v1` signature with a nonce never seen in 10 minutes; a valid one is answered `202`
//! and handed to the queue, which fires `ServiceWebhookReceived` for the owning Unit's listeners
//! (ADR-plugin-manager-inbound-service-webhook).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-inbound-service-webhook

use laravel::cache;
use laravel::http::middleware::{LimitBody, Throttle};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::rate_limit::{self, Limit};
use laravel::routing::Router;
use serde::Deserialize;
use serde_json::Value;

use crate::compat_foundation::application::change_origin::{ChangeOrigin, Source};
use crate::plugin_manager::application::config::PluginManagerConfig;
use crate::plugin_manager::application::events::ServiceWebhookReceived;
use crate::plugin_manager::application::records::{Actor, LogEntry, find_record, write_log};
use crate::plugin_manager::application::service_handle::read_secret;
use crate::plugin_manager::application::service_records::find_service;
use crate::plugin_manager::application::service_signature::{
    HEADER_NONCE, HEADER_SERVICE, HEADER_SIGNATURE, HEADER_TIMESTAMP, NONCE_TTL_SECS, SignedParts, check_timestamp,
    valid_nonce, verify,
};
use crate::plugin_manager::domain::manifest::{Manifest, parse};
use crate::plugin_manager::domain::permissions::SERVICE_WEBHOOK;
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};

/// Largest webhook body, in megabytes.
const MAX_BODY_MB: usize = 1;

/// Body of a webhook message.
#[derive(Debug, Deserialize)]
struct WebhookMessage {
    capability: String,
    event: String,
    #[serde(default)]
    data: Value,
}

/// Queued hand-off of a verified message: fires the event outside the service's request.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, Queueable)]
pub struct DispatchServiceWebhook {
    /// Service key.
    pub key: String,
    /// Capability.
    pub capability: String,
    /// Event name.
    pub event: String,
    /// `data` as JSON text.
    pub payload: String,
    /// Nonce (idempotency key).
    pub nonce: String,
}

/// WHY retried: the service was already told its message is accepted and will not send it again, so a failure of a
/// listener (the database is down) must not lose it. Listeners are idempotent (`ServiceWebhookReceived`).
#[job(name = "core.extension.service_webhook", tries = 5, backoff = [10.seconds(), 1.minutes(), 10.minutes()])]
impl DispatchServiceWebhook {
    async fn handle(self) -> laravel::Result<()> {
        ServiceWebhookReceived {
            key: self.key,
            capability: self.capability,
            event: self.event,
            payload: self.payload,
            nonce: self.nonce,
        }
        .dispatch()
        .await
    }
}

/// Mounts the webhook route (no session, no CSRF: the signature replaces them), `per_minute` calls per client. What one
/// service may send is counted once its signature is known to be right ([`receive`]).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub fn routes(route: &mut Router, per_minute: u32) {
    route
        .post("/ext/{key}/webhook", receive)
        .middleware(LimitBody::megabytes(MAX_BODY_MB))
        .middleware(Throttle::per_minute(per_minute.max(1)).bucket("gp247-extension-webhook"));
}

/// Key and limit counting the messages of service `key`, whatever addresses they come from.
fn service_limit(key: &str) -> (String, Limit) {
    let per_minute = laravel::config()
        .section::<PluginManagerConfig>()
        .webhook_rate_per_minute
        .max(1);
    (
        format!("gp247-extension-webhook-service|{key}"),
        Limit::per_minute(per_minute),
    )
}

/// The approved manifest of service `key` when it may call back (activated, `service.webhook` approved).
async fn webhook_manifest(key: &str) -> laravel::Result<Option<Manifest>> {
    let Some(record) = find_record(ExtensionGroup::Plugins, key).await? else {
        return Ok(None);
    };
    if record.tier() != Some(Tier::Service) || record.active().is_none() {
        return Ok(None);
    }
    if !record.approved_permissions().contains(SERVICE_WEBHOOK) {
        return Ok(None);
    }
    Ok(find_service(key)
        .await?
        .and_then(|row| row.manifest)
        .and_then(|text| parse(text.as_bytes()).ok())
        .map(|p| p.manifest))
}

/// Logs a refused message at most once per service and minute (a flood must not fill the log).
async fn note_refusal(key: &str, code: &str) {
    let minute = laravel::now().timestamp().as_second() / 60;
    let counter = format!("gp247:ext:svc:{key}:webhook-refused:{minute}");
    if matches!(cache::increment_or_add(&counter, 1, 2.minutes()).await, Ok(1)) {
        write_log(
            &Actor::cli(),
            LogEntry {
                action: "webhook_rejected",
                group: ExtensionGroup::Plugins.as_str(),
                key,
                version: None,
                store: None,
                outcome: "rejected",
                code: Some(code),
                detail: None,
            },
        )
        .await;
    }
}

/// Whether the signature headers of `request` are valid for `secret`.
fn signed_by(request: &Request, secret: &str, body: &[u8]) -> Result<String, &'static str> {
    let header = |name: &str| request.header(name).map(str::to_string);
    let (Some(timestamp), Some(nonce), Some(signature)) =
        (header(HEADER_TIMESTAMP), header(HEADER_NONCE), header(HEADER_SIGNATURE))
    else {
        return Err("signature_missing");
    };
    let now = laravel::now().timestamp().as_second();
    let timestamp = check_timestamp(&timestamp, now).map_err(|_| "signature_expired")?;
    if !valid_nonce(&nonce) {
        return Err("signature_missing");
    }
    let path_and_query = request
        .uri()
        .path_and_query()
        .map_or_else(|| request.path().to_string(), |p| p.as_str().to_string());
    let parts = SignedParts {
        method: request.method().as_str(),
        path_and_query: &path_and_query,
        timestamp,
        nonce: &nonce,
        body,
    };
    verify(secret, &signature, &parts).map_err(|_| "signature_invalid")?;
    Ok(nonce)
}

/// Receives a message: `404` for an unknown service or one not allowed to call back, `401` for a missing, wrong,
/// stale or replayed signature, `429` past the messages one service may send in a minute, `422` for a capability the
/// service was not approved for, `202` otherwise.
///
/// # Errors
///
/// The statuses above; database, cache and queue failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub async fn receive(Params(key): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(manifest) = webhook_manifest(&key).await? else {
        laravel::abort!(404);
    };
    let body = request.content().map(|b| b.to_vec()).unwrap_or_default();
    let refuse = async |code: &str| {
        note_refusal(&key, code).await;
        laravel::abort(401)
    };
    if request.header(HEADER_SERVICE) != Some(key.as_str()) {
        return Err(refuse("signature_missing").await);
    }
    let Some(secret) = read_secret(&key).await else {
        return Err(refuse("secret_unreadable").await);
    };
    let nonce = match signed_by(&request, &secret, &body) {
        Ok(nonce) => nonce,
        Err(code) => return Err(refuse(code).await),
    };
    // WHY only now: counted before the signature, calls of strangers would use up the limit and shut the service out. And
    // before the nonce is spent, so the service may send the very same message again a little later.
    let (counter, limit) = service_limit(&key);
    rate_limit::check(&counter, limit).await??;
    let fresh = cache::add(
        &format!("gp247:ext:svc:{key}:nonce:{nonce}"),
        true,
        NONCE_TTL_SECS.seconds(),
    )
    .await?;
    if !fresh {
        return Err(refuse("replayed").await);
    }
    rate_limit::hit(&counter, limit).await?;
    // WHY: what follows is done by the service, not by a visitor of the shop.
    ChangeOrigin::begin(Source::System);
    let Ok(message) = serde_json::from_slice::<WebhookMessage>(&body) else {
        laravel::abort!(422);
    };
    if !manifest.capabilities.iter().any(|c| c.name == message.capability) {
        note_refusal(&key, "capability_not_approved").await;
        laravel::abort!(422);
    }
    DispatchServiceWebhook {
        key: key.clone(),
        capability: message.capability,
        event: message.event,
        payload: message.data.to_string(),
        nonce,
    }
    .dispatch()
    .await?;
    Ok((StatusCode::ACCEPTED, "").into_response())
}
