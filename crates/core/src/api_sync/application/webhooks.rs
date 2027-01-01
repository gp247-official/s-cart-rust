//! Webhooks: where events are sent, which kinds, and the key each is signed with. The keys live with the other secrets of the
//! site, encrypted, so changing the site's encryption key covers them too.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-webhook-register

use std::collections::BTreeMap;
use std::net::IpAddr;

use laravel::db::{self, col, values};
use laravel::http::client::reqwest::Url;
use laravel::time::civil::DateTime;
use serde::Serialize;

use super::clock::stamp;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::StoreId;
use crate::kernel::network::is_internal;
use crate::plugin_manager::application::service_client::lookup;

/// Table of the webhooks.
pub const TABLE: &str = "gp247_api_webhook";
/// Table of what they are owed and were sent.
pub const DELIVERY_TABLE: &str = "gp247_api_webhook_delivery";
/// Longest address.
pub const URL_MAX: usize = 500;
/// Letters and digits of a signing key.
const SECRET_LENGTH: usize = 64;
/// `code` of the rows of the signing keys.
const SECRET_CODE: &str = "api_webhook";
/// Deliveries shown per webhook.
const HISTORY: i64 = 20;

/// Why an address is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the address of a webhook must be https and public")]
pub struct AddressRefused;

/// The address in `url` when it is `https`, carries no user name, uses port 443 or one above 1023, and is not itself a
/// private address. What a name resolves to is looked at by [`leads_outside`], and again at every connection.
///
/// # Errors
///
/// [`AddressRefused`].
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub fn checked_address(url: &str) -> Result<Url, AddressRefused> {
    let url = url.trim();
    let parsed = Url::parse(url).map_err(|_| AddressRefused)?;
    let port = parsed.port_or_known_default().unwrap_or(0);
    let refused = url.len() > URL_MAX
        || parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || (port != 443 && port < 1024)
        || literal(&parsed).is_some_and(is_internal)
        || parsed.host_str().is_none_or(str::is_empty);
    if refused { Err(AddressRefused) } else { Ok(parsed) }
}

/// The address written as a number in `url`.
fn literal(url: &Url) -> Option<IpAddr> {
    url.host_str()?.trim_matches(['[', ']']).parse().ok()
}

/// Whether everything the name in `url` resolves to is on the public network.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub async fn leads_outside(url: &Url) -> bool {
    if let Some(ip) = literal(url) {
        return !is_internal(ip);
    }
    let Some(host) = url.host_str() else { return false };
    match lookup(host.to_owned()).await {
        Ok(found) => !found.is_empty() && !found.iter().any(|address| is_internal(address.ip())),
        Err(_) => false,
    }
}

/// A delivery as the screen shows it.
#[derive(Debug, Clone, Serialize)]
pub struct DeliveryView {
    id: i64,
    /// Kind of the event; none once the event was cleaned.
    kind: Option<String>,
    event_id: i64,
    status: String,
    attempts: i16,
    next_attempt_at: Option<DateTime>,
    last_status_code: Option<i16>,
    last_error: Option<String>,
    updated_at: Option<DateTime>,
}

/// A webhook as the screen shows it. Its key is never among it.
#[derive(Debug, Clone, Serialize)]
pub struct WebhookView {
    /// Id.
    pub id: i64,
    /// Address.
    pub url: String,
    /// Kinds of events sent.
    pub event_types: Vec<String>,
    /// Whether events are sent.
    pub active: bool,
    /// Whether it was switched off for failing too often.
    pub auto_disabled: bool,
    /// The last deliveries, newest first.
    pub deliveries: Vec<DeliveryView>,
}

/// A webhook as stored.
#[derive(Debug, db::FromRow)]
struct WebhookRow {
    id: i64,
    url: String,
    event_types: String,
    status: i16,
    disabled_reason: Option<String>,
}

/// A delivery as stored, with the kind of its event.
#[derive(Debug, db::FromRow)]
struct DeliveryRow {
    webhook_id: i64,
    id: i64,
    kind: Option<String>,
    event_id: i64,
    status: String,
    attempts: i16,
    next_attempt_at: Option<DateTime>,
    last_status_code: Option<i16>,
    last_error: Option<String>,
    updated_at: Option<DateTime>,
}

/// Every webhook with its last deliveries.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub async fn list() -> laravel::Result<Vec<WebhookView>> {
    let rows = db::table(TABLE)
        .select(["id", "url", "event_types", "status", "disabled_reason"])
        .order_by(col("id").asc())
        .get::<WebhookRow>()
        .await?;
    let mut sent: BTreeMap<i64, Vec<DeliveryView>> = BTreeMap::new();
    let deliveries: Vec<DeliveryRow> = db::query!(
        "SELECT d.webhook_id, d.id, e.type AS kind, d.event_id, d.status, d.attempts, d.next_attempt_at, d.last_status_code,
                d.last_error, d.updated_at
         FROM gp247_api_webhook w
         CROSS JOIN LATERAL (SELECT * FROM gp247_api_webhook_delivery WHERE webhook_id = w.id ORDER BY id DESC LIMIT {HISTORY}) d
         LEFT JOIN gp247_api_event e ON e.id = d.event_id
         ORDER BY d.id DESC"
    )
    .select_as()
    .await?;
    for row in deliveries {
        sent.entry(row.webhook_id).or_default().push(DeliveryView {
            id: row.id,
            kind: row.kind,
            event_id: row.event_id,
            status: row.status,
            attempts: row.attempts,
            next_attempt_at: row.next_attempt_at,
            last_status_code: row.last_status_code,
            last_error: row.last_error,
            updated_at: row.updated_at,
        });
    }
    Ok(rows
        .into_iter()
        .map(|row| WebhookView {
            deliveries: sent.remove(&row.id).unwrap_or_default(),
            id: row.id,
            url: row.url,
            event_types: serde_json::from_str(&row.event_types).unwrap_or_default(),
            active: row.status == 1,
            auto_disabled: row.status != 1 && row.disabled_reason.is_some(),
        })
        .collect())
}

/// What the owner chose for a webhook, checked.
#[derive(Debug, Clone)]
pub struct WebhookInput {
    /// Address.
    pub url: String,
    /// Kinds of events to send.
    pub event_types: Vec<String>,
    /// Whether to send.
    pub active: bool,
}

/// Creates a webhook and returns the key its messages are signed with, which is not shown again.
///
/// # Errors
///
/// Database failures; the site has no encryption key.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub async fn create(input: &WebhookInput) -> laravel::Result<String> {
    let (types, status, now) = (
        serde_json::to_string(&input.event_types)?,
        i16::from(input.active),
        stamp(),
    );
    let url = input.url.as_str();
    db::transaction(async |_| {
        let id = db::query!(
            "INSERT INTO gp247_api_webhook (url, event_types, secret, status, consecutive_failures, created_at, updated_at)
             VALUES ({url}, {types}, '', {status}, 0, {now}, {now}) RETURNING id"
        )
        .scalar::<i64>()
        .await?;
        let id = id.ok_or_else(|| laravel::Error::msg("the new webhook has no id"))?;
        new_secret(id).await
    })
    .await
}

/// Changes webhook `id`; `false` when it is gone. Turning it on again starts its count of failures afresh; what it is still owed
/// is sent then.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub async fn update(id: i64, input: &WebhookInput) -> laravel::Result<bool> {
    let (types, status, now) = (
        serde_json::to_string(&input.event_types)?,
        i16::from(input.active),
        stamp(),
    );
    let url = input.url.as_str();
    let changed = db::query!(
        "UPDATE gp247_api_webhook
         SET url = {url}, event_types = {types}, updated_at = {now},
             consecutive_failures = CASE WHEN {status}::smallint = 1 AND status <> 1 THEN 0 ELSE consecutive_failures END,
             disabled_reason = CASE WHEN {status}::smallint = 1 THEN NULL ELSE disabled_reason END,
             status = {status}
         WHERE id = {id}"
    )
    .update()
    .await?;
    Ok(changed > 0)
}

/// Gives webhook `id` another key; the old one is void at once. `None` when the webhook is gone.
///
/// # Errors
///
/// Database failures; the site has no encryption key.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub async fn renew_secret(id: i64) -> laravel::Result<Option<String>> {
    db::transaction(async |_| {
        // WHY locked: a webhook being removed must not leave a key behind.
        let known = db::query!("SELECT id FROM gp247_api_webhook WHERE id = {id} FOR UPDATE")
            .scalar::<i64>()
            .await?;
        match known {
            Some(id) => new_secret(id).await.map(Some),
            None => Ok(None),
        }
    })
    .await
}

/// Removes webhook `id` with its key and its deliveries; `false` when it is gone.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub async fn remove(id: i64) -> laravel::Result<bool> {
    db::transaction(async |_| {
        let removed = db::table(TABLE).filter(col("id").eq(id)).delete().await?;
        db::table(DELIVERY_TABLE)
            .filter(col("webhook_id").eq(id))
            .delete()
            .await?;
        db::table("gp247_admin_config")
            .filter(col("key").eq(secret_key(id)))
            .filter(col("code").eq(SECRET_CODE))
            .delete()
            .await?;
        Ok(removed > 0)
    })
    .await
}

/// Setting that holds the key of webhook `id`.
fn secret_key(id: i64) -> String {
    format!("api_webhook_{id}_secret")
}

/// Makes and stores a key for webhook `id`.
async fn new_secret(id: i64) -> laravel::Result<String> {
    let secret = laravel::str::random(SECRET_LENGTH);
    let sealed = laravel::resolve::<CoreConfigRepository>().await?.seal(&secret)?;
    let now = laravel::now();
    db::table("gp247_admin_config")
        .upsert(
            [values! {
                group: "global",
                code: SECRET_CODE,
                key: secret_key(id),
                value: sealed,
                security: 1_i32,
                store_id: StoreId::GLOBAL,
                sort: 0_i32,
                detail: "",
                created_at: now.clone(),
                updated_at: now,
            }],
            ["key", "store_id"],
            ["value", "security", "updated_at"],
        )
        .await?;
    Ok(secret)
}

/// The key of webhook `id`, read from the database each time: a key just replaced must not sign anything more.
///
/// # Errors
///
/// Database failures; the key cannot be decrypted.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-delivery
pub async fn secret_of(id: i64) -> laravel::Result<String> {
    let (key, store) = (secret_key(id), StoreId::global());
    let store = store.as_str();
    let sealed = db::query!("SELECT value FROM gp247_admin_config WHERE key = {key} AND store_id = {store}")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .ok_or_else(|| laravel::Error::msg("a webhook has no signing key"))?;
    Ok(laravel::resolve::<CoreConfigRepository>().await?.unseal(&sealed)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_must_be_https_public_and_without_a_password() {
        for good in [
            "https://erp.example.com/hook",
            " https://erp.example.com:8443/hook?x=1 ",
            "https://93.184.216.34/",
            "https://[2606:2800:220:1:248:1893:25c8:1946]/hook",
        ] {
            assert!(checked_address(good).is_ok(), "{good}");
        }
        let long = format!("https://erp.example.com/{}", "a".repeat(URL_MAX));
        for bad in [
            "",
            "erp.example.com",
            "http://erp.example.com/hook",
            "ftp://erp.example.com",
            "https://user@erp.example.com",
            "https://user:pass@erp.example.com",
            "https://erp.example.com:22/",
            "https://127.0.0.1/",
            "https://0x7f.1/",
            "https://10.0.0.5:8443/",
            "https://169.254.169.254/latest",
            "https://[::1]/",
            "https://[::ffff:10.0.0.1]/",
            long.as_str(),
        ] {
            assert!(checked_address(bad).is_err(), "{bad}");
        }
    }
}
