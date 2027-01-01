//! The one door to external service plugins (P2): a dedicated framework HTTP client whose `before_sending` hook
//! signs every attempt with `v1` (fresh timestamp and nonce per retry), whose resolver refuses private addresses
//! after resolution (against DNS rebinding), which follows no redirect and uses no proxy, and which checks the
//! signature of every response (ADR-plugin-manager-external-service-client).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-external-service-client

use std::collections::HashMap;
use std::fmt;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::task::{Poll, Waker};

use laravel::http::client::reqwest::dns::{Addrs, Name, Resolve, Resolving};
use laravel::http::client::reqwest::{self, Method, Url};
use laravel::http::client::{Client, Error, PendingRequest, StreamedResponse};
use laravel::prelude::*;
use laravel::stream::StreamExt;
use serde_json::Value;

use crate::plugin_manager::application::service_signature::{
    HEADER_NONCE, HEADER_SERVICE, HEADER_SIGNATURE, HEADER_TIMESTAMP, SignedParts, check_timestamp, response_method,
    sign, valid_nonce, verify,
};
use crate::plugin_manager::domain::circuit::CallOutcome;
use crate::plugin_manager::domain::network_policy::{Reach, may_connect};

/// Largest response body accepted from a service.
pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
/// Time allowed to open a connection, in milliseconds.
const CONNECT_TIMEOUT_MS: i64 = 3000;
/// Retries of an idempotent call after the first attempt.
const IDEMPOTENT_RETRIES: u32 = 2;
/// Wait before the first retry, in milliseconds (doubled for each further retry).
const RETRY_DELAY_MS: u32 = 200;

/// A call to a service: method, path under the base URL, JSON body, time limit and whether it may be retried.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceCall {
    /// HTTP method.
    pub method: Method,
    /// Path under the base URL, starting with `/`.
    pub path: String,
    /// JSON body.
    pub body: Option<Value>,
    /// Time limit of the whole call (every attempt), in milliseconds.
    pub timeout_ms: u64,
    /// Safe to send twice (reads, quotes, calls with an idempotency key).
    pub idempotent: bool,
}

impl ServiceCall {
    /// A `GET` of `path` (idempotent), 5 s.
    pub fn get(path: impl Into<String>) -> Self {
        Self {
            method: Method::GET,
            path: path.into(),
            body: None,
            timeout_ms: 5000,
            idempotent: true,
        }
    }

    /// A `POST` of `body` to `path` (not retried), 5 s.
    pub fn post(path: impl Into<String>, body: Value) -> Self {
        Self {
            method: Method::POST,
            path: path.into(),
            body: Some(body),
            timeout_ms: 5000,
            idempotent: false,
        }
    }

    /// The same call with a time limit of `ms` milliseconds.
    #[must_use]
    pub fn timeout_ms(mut self, ms: u64) -> Self {
        self.timeout_ms = ms;
        self
    }

    /// The same call, marked safe to retry.
    #[must_use]
    pub fn idempotent(mut self) -> Self {
        self.idempotent = true;
        self
    }
}

/// Where and with which key a service is called. The key never leaves the process.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Clone)]
pub struct ServiceTarget {
    /// Service key.
    pub key: String,
    /// Base URL (`https://svc.example/gp247`).
    pub base_url: String,
    /// The service may live on a private network.
    pub allow_private_network: bool,
    secret: String,
}

impl ServiceTarget {
    /// A target with its shared key.
    pub fn new(
        key: impl Into<String>,
        base_url: impl Into<String>,
        allow_private_network: bool,
        secret: String,
    ) -> Self {
        Self {
            key: key.into(),
            base_url: base_url.into(),
            allow_private_network,
            secret,
        }
    }
}

impl fmt::Debug for ServiceTarget {
    /// Lists the target with the shared key redacted.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceTarget")
            .field("key", &self.key)
            .field("base_url", &self.base_url)
            .field("allow_private_network", &self.allow_private_network)
            .field("secret", &"<redacted>")
            .finish()
    }
}

/// Why a call failed; [`ServiceCallError::outcome`] says whether it counts against the service.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServiceCallError {
    /// The URL is malformed, not `https`, carries credentials, or points at a blocked address.
    #[error("the service address is not allowed")]
    Blocked,
    /// No response: connection refused, timeout, address refused after resolution.
    #[error("the service did not answer")]
    Unreachable,
    /// A response arrived but its signature, size or body is wrong.
    #[error("the service answered with an invalid response")]
    BadResponse,
    /// The service answered with a non-success status.
    #[error("the service answered {0}")]
    Status(u16),
}

impl ServiceCallError {
    /// How the call ended, for the circuit breaker.
    pub fn outcome(&self) -> Option<CallOutcome> {
        match self {
            Self::Blocked => None,
            Self::Unreachable => Some(CallOutcome::Unreachable),
            Self::BadResponse => Some(CallOutcome::BadResponse),
            Self::Status(status) => Some(CallOutcome::Status(*status)),
        }
    }

    /// Stable code for logs and screens.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Blocked => "service_address_blocked",
            Self::Unreachable => "service_unreachable",
            Self::BadResponse => "service_bad_response",
            Self::Status(_) => "service_error_status",
        }
    }
}

/// A verified response of a service.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceResponse {
    /// HTTP status.
    pub status: u16,
    /// Body as JSON (`Null` when empty).
    pub body: Value,
}

/// Shared keys of the calls in flight, by call id, read by the signing hook.
type KeyRing = Arc<RwLock<HashMap<String, String>>>;
/// Header naming one call, so the signing hook finds that call's key (never the key itself; not signed).
pub const HEADER_CALL: &str = "x-gp247-call";

/// Resolver refusing every address the network policy blocks (or, for services allowed on a private network,
/// nothing).
struct GuardedResolver {
    reach: Reach,
}

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_ascii_lowercase();
        let reach = self.reach;
        Box::pin(async move {
            let found: Vec<SocketAddr> = lookup(host.clone()).await?;
            let allowed: Vec<SocketAddr> = found.into_iter().filter(|addr| may_connect(addr.ip(), reach)).collect();
            if allowed.is_empty() {
                tracing::warn!(%host, "a service host resolves only to blocked addresses");
                return Err("the service host resolves to a blocked address".into());
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

/// A one-shot result handed from a resolver thread to the waiting future.
type Slot = Arc<Mutex<(Option<std::io::Result<Vec<SocketAddr>>>, Option<Waker>)>>;

/// Resolves `host` on a thread of its own: the transport calls the resolver outside any application context,
/// where the framework's blocking pool cannot be used, and a lookup must not block a runtime worker.
pub(crate) async fn lookup(host: String) -> Result<Vec<SocketAddr>, Box<dyn std::error::Error + Send + Sync>> {
    let slot: Slot = Arc::default();
    let writer = Arc::clone(&slot);
    std::thread::Builder::new()
        .name("gp247-service-dns".into())
        .spawn(move || {
            let found = (host.as_str(), 0).to_socket_addrs().map(Iterator::collect::<Vec<_>>);
            let mut state = writer.lock().unwrap_or_else(PoisonError::into_inner);
            state.0 = Some(found);
            if let Some(waker) = state.1.take() {
                waker.wake();
            }
        })?;
    let found = std::future::poll_fn(|cx| {
        let mut state = slot.lock().unwrap_or_else(PoisonError::into_inner);
        match state.0.take() {
            Some(found) => Poll::Ready(found),
            None => {
                state.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    })
    .await?;
    Ok(found)
}

/// Path and query of `url` as signed.
fn path_and_query(url: &Url) -> String {
    match url.query() {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_string(),
    }
}

/// Signs `request` with the key of the call it names; a request naming no call in flight is sent unsigned and
/// the service refuses it.
fn sign_request(keys: &KeyRing, request: PendingRequest) -> PendingRequest {
    let Some(call) = request.header_value(HEADER_CALL).map(str::to_string) else {
        return request;
    };
    let Some(secret) = keys.read().unwrap_or_else(PoisonError::into_inner).get(&call).cloned() else {
        return request.header(HEADER_SIGNATURE, "unsigned");
    };
    let Ok(url) = request.url() else { return request };
    let body = request.body_bytes().unwrap_or_default();
    let (Some(timestamp), Some(nonce)) = (
        request
            .header_value(HEADER_TIMESTAMP)
            .and_then(|t| t.parse::<i64>().ok()),
        request.header_value(HEADER_NONCE).map(str::to_string),
    ) else {
        return request.header(HEADER_SIGNATURE, "unsigned");
    };
    let signature = sign(
        &secret,
        &SignedParts {
            method: request.method().as_str(),
            path_and_query: &path_and_query(&url),
            timestamp,
            nonce: &nonce,
            body: &body,
        },
    );
    request.header(HEADER_SIGNATURE, signature)
}

/// Checks the URL of a call: `https` (or `http`, which then only goes to a private network, when allowed), no credentials, a host, and —
/// when the host is an IP literal, which skips the resolver — an allowed address.
///
/// # Errors
///
/// [`ServiceCallError::Blocked`].
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub fn check_url(url: &str, allow_private_network: bool) -> Result<Url, ServiceCallError> {
    let parsed = Url::parse(url).map_err(|_| ServiceCallError::Blocked)?;
    let scheme_ok = parsed.scheme() == "https" || (allow_private_network && parsed.scheme() == "http");
    if !scheme_ok || !parsed.username().is_empty() || parsed.password().is_some() || url.len() > 255 {
        return Err(ServiceCallError::Blocked);
    }
    let host = parsed.host_str().ok_or(ServiceCallError::Blocked)?;
    let literal = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .ok();
    let reach = Reach::of(parsed.scheme(), allow_private_network);
    if literal.is_some_and(|ip| !may_connect(ip, reach)) {
        return Err(ServiceCallError::Blocked);
    }
    Ok(parsed)
}

/// The client every service call goes through: one pool whose resolver refuses private addresses, one for the
/// services an administrator allowed on a private network, one for those called there without encryption. Each call registers its key under its own call id
/// for the signing hook and removes it when done, so concurrent calls (and a key change) never mix keys.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub struct ExternalServiceClient {
    public: Client,
    private: Client,
    plain: Client,
    keys: KeyRing,
}

impl Default for ExternalServiceClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Removes the key of a call from the ring when the call ends (also on early return or panic).
struct CallKey<'a> {
    keys: &'a KeyRing,
    id: String,
}

impl Drop for CallKey<'_> {
    fn drop(&mut self) {
        self.keys
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.id);
    }
}

/// A client with its own pool that calls itself `agent` and opens connections only within `reach`: it follows no redirect,
/// uses no proxy, and looks at each address when it connects, so a name that changes its address after a check gains nothing.
/// An address written as a number skips the resolver: check the URL first.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub(crate) fn guarded_http(agent: &str, reach: Reach) -> Client {
    Client::new()
        .connect_timeout(CONNECT_TIMEOUT_MS.milliseconds())
        .user_agent(agent)
        .configure_transport(move |transport| {
            transport
                .redirect(reqwest::redirect::Policy::none())
                // WHY: with HTTP/2 a call that ran out of time leaves its connection open, and the next call waits on it
                // again.
                .http1_only()
                .no_proxy()
                .dns_resolver(Arc::new(GuardedResolver { reach }))
        })
}

/// A guarded client with the signing hook over `keys`.
fn service_http(keys: &KeyRing, reach: Reach) -> Client {
    let hook_keys = Arc::clone(keys);
    guarded_http("GP247-Service-Client/1", reach).before_sending(move |request| sign_request(&hook_keys, request))
}

impl ExternalServiceClient {
    /// The pools and the signing hook.
    pub fn new() -> Self {
        let keys: KeyRing = Arc::default();
        Self {
            public: service_http(&keys, Reach::Public),
            private: service_http(&keys, Reach::Private),
            plain: service_http(&keys, Reach::PrivateOnly),
            keys,
        }
    }

    /// Sends `call` to `target` and verifies the response. Idempotent calls are retried on no answer, 5xx or
    /// 429, each attempt built again (fresh nonce) and all of them within `call.timeout_ms`.
    ///
    /// # Errors
    ///
    /// [`ServiceCallError`]: blocked address, no answer, invalid or unsigned response, non-success status.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
    pub async fn send(&self, target: &ServiceTarget, call: &ServiceCall) -> Result<ServiceResponse, ServiceCallError> {
        let base = target.base_url.trim_end_matches('/');
        let url = check_url(&format!("{base}{}", call.path), target.allow_private_network)?;
        let id = laravel::str::uuid().simple().to_string();
        self.keys
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.clone(), target.secret.clone());
        let _registered = CallKey {
            keys: &self.keys,
            id: id.clone(),
        };
        let response = self.attempts(target, call, &url, &id).await?;
        verify_response(&target.secret, &url, &response)?;
        let status = response.status;
        if !(200..300).contains(&status) {
            return Err(ServiceCallError::Status(status));
        }
        let body = if response.body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&response.body).map_err(|_| ServiceCallError::BadResponse)?
        };
        Ok(ServiceResponse { status, body })
    }

    /// Runs the attempts of `call` within its time limit; the last outcome wins.
    async fn attempts(
        &self,
        target: &ServiceTarget,
        call: &ServiceCall,
        url: &Url,
        id: &str,
    ) -> Result<RawResponse, ServiceCallError> {
        let budget = std::time::Duration::from_millis(call.timeout_ms.max(1));
        let started = std::time::Instant::now();
        let attempts = if call.idempotent { IDEMPOTENT_RETRIES + 1 } else { 1 };
        let mut attempt = 1;
        // WHY a loop of fresh requests instead of the client's `retry`: a retried request is sent as built, so
        // it would carry the first attempt's nonce and the service would refuse it as a replay.
        loop {
            let left = budget.saturating_sub(started.elapsed());
            let outcome = self.attempt(target, call, url, id, left).await;
            let retry = match &outcome {
                Err(ServiceCallError::Unreachable) => true,
                Ok(response) => response.status >= 500 || response.status == 429,
                Err(_) => false,
            };
            let delay = std::time::Duration::from_millis(u64::from(RETRY_DELAY_MS << (attempt - 1)));
            let time_left = budget.saturating_sub(started.elapsed()) > delay;
            if !retry || attempt >= attempts || !time_left {
                return outcome;
            }
            laravel::task::sleep(i64::try_from(delay.as_millis()).unwrap_or(i64::MAX).milliseconds()).await;
            attempt += 1;
        }
    }

    /// One attempt within `left`, body included: a newly built request, so the signing hook gives it its own
    /// timestamp and nonce.
    async fn attempt(
        &self,
        target: &ServiceTarget,
        call: &ServiceCall,
        url: &Url,
        id: &str,
        left: std::time::Duration,
    ) -> Result<RawResponse, ServiceCallError> {
        let millis = i64::try_from(left.as_millis().max(1)).unwrap_or(i64::MAX);
        let http = match Reach::of(url.scheme(), target.allow_private_network) {
            Reach::Public => &self.public,
            Reach::Private => &self.private,
            Reach::PrivateOnly => &self.plain,
        };
        let nonce = laravel::str::uuid().simple().to_string();
        let mut request = http
            .request(call.method.clone(), url.as_str())
            .header(HEADER_SERVICE, &target.key)
            .header(HEADER_CALL, id)
            .header(HEADER_TIMESTAMP, laravel::now().timestamp().as_second().to_string())
            .header(HEADER_NONCE, &nonce)
            .accept_json()
            .timeout(millis.milliseconds())
            .total_timeout(millis.milliseconds());
        if let Some(body) = &call.body {
            request = request.json(body);
        }
        let exchange = async {
            let streamed = match request.stream().await {
                Ok(streamed) => streamed,
                Err(Error::Status(response)) => StreamedResponse::from(*response),
                Err(_) => return Err(ServiceCallError::Unreachable),
            };
            read_capped(streamed, nonce).await
        };
        // WHY a limit of our own: once a response is streamed, the client's limits only bound the wait for each
        // next piece, so a service dripping its body would hold the call far past `left`.
        laravel::task::timeout(millis.milliseconds(), exchange)
            .await
            .unwrap_or(Err(ServiceCallError::Unreachable))
    }
}

/// A response read with its size capped, and the nonce of the request it answers.
struct RawResponse {
    status: u16,
    headers: reqwest::header::HeaderMap,
    body: Vec<u8>,
    nonce: String,
}

/// Reads `streamed` chunk by chunk and stops past [`MAX_RESPONSE_BYTES`] (a huge answer never fills the memory).
async fn read_capped(streamed: StreamedResponse, nonce: String) -> Result<RawResponse, ServiceCallError> {
    let declared = streamed
        .header("content-length")
        .and_then(|l| l.parse::<usize>().ok())
        .unwrap_or(0);
    if declared > MAX_RESPONSE_BYTES {
        return Err(ServiceCallError::BadResponse);
    }
    let status = streamed.status().as_u16();
    let headers = streamed.headers().clone();
    let mut body = Vec::new();
    let mut chunks = streamed.chunks();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(|_| ServiceCallError::Unreachable)?;
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(ServiceCallError::BadResponse);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(RawResponse {
        status,
        headers,
        body,
        nonce,
    })
}

/// Checks the `v1` signature of a response: method line `RESPONSE <status>`, path of the request, the request's
/// own nonce echoed back (a recorded answer to another request does not verify), fresh timestamp.
fn verify_response(secret: &str, url: &Url, response: &RawResponse) -> Result<(), ServiceCallError> {
    let header = |name: &str| {
        response
            .headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let (Some(timestamp), Some(nonce), Some(signature)) =
        (header(HEADER_TIMESTAMP), header(HEADER_NONCE), header(HEADER_SIGNATURE))
    else {
        return Err(ServiceCallError::BadResponse);
    };
    let now = laravel::now().timestamp().as_second();
    let timestamp = check_timestamp(&timestamp, now).map_err(|_| ServiceCallError::BadResponse)?;
    if !valid_nonce(&nonce) || nonce != response.nonce {
        return Err(ServiceCallError::BadResponse);
    }
    let method = response_method(response.status);
    let parts = SignedParts {
        method: &method,
        path_and_query: &path_and_query(url),
        timestamp,
        nonce: &nonce,
        body: &response.body,
    };
    verify(secret, &signature, &parts).map_err(|_| ServiceCallError::BadResponse)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_must_be_https_without_credentials_or_blocked_literals() {
        assert!(check_url("https://svc.example/gp247", false).is_ok());
        assert_eq!(check_url("http://svc.example", false), Err(ServiceCallError::Blocked));
        assert!(check_url("http://svc.local:8080", true).is_ok());
        assert_eq!(
            check_url("https://user:pw@svc.example", false),
            Err(ServiceCallError::Blocked)
        );
        assert_eq!(check_url("https://127.0.0.1/x", false), Err(ServiceCallError::Blocked));
        assert_eq!(
            check_url("https://169.254.169.254/latest", false),
            Err(ServiceCallError::Blocked)
        );
        assert_eq!(check_url("https://[::1]/x", false), Err(ServiceCallError::Blocked));
        assert_eq!(
            check_url("https://[::ffff:10.0.0.1]/x", false),
            Err(ServiceCallError::Blocked)
        );
        assert!(check_url("https://10.0.0.1/x", true).is_ok());
        assert_eq!(check_url("not a url", false), Err(ServiceCallError::Blocked));
        assert_eq!(check_url("ftp://svc.example", true), Err(ServiceCallError::Blocked));
    }

    #[test]
    fn errors_map_to_circuit_outcomes_and_codes() {
        assert_eq!(ServiceCallError::Blocked.outcome(), None);
        assert_eq!(ServiceCallError::Unreachable.outcome(), Some(CallOutcome::Unreachable));
        assert_eq!(ServiceCallError::Status(503).outcome(), Some(CallOutcome::Status(503)));
        assert_eq!(ServiceCallError::BadResponse.code(), "service_bad_response");
        let target = ServiceTarget::new("Svc", "https://x", false, "secret-value".into());
        assert!(!format!("{target:?}").contains("secret-value"));
    }

    #[test]
    fn calls_carry_their_retry_policy() {
        let get = ServiceCall::get("/health").timeout_ms(1000);
        assert!(get.idempotent && get.timeout_ms == 1000);
        let post = ServiceCall::post("/quote", serde_json::json!({})).idempotent();
        assert!(post.idempotent && post.method == Method::POST);
    }

    #[laravel::test]
    async fn the_resolver_refuses_names_that_resolve_to_internal_addresses() {
        let resolver = GuardedResolver { reach: Reach::Public };
        let name: Name = "localhost".parse().expect("valid name");
        assert!(resolver.resolve(name).await.is_err());
        let allowed = GuardedResolver { reach: Reach::Private };
        let name: Name = "localhost".parse().expect("valid name");
        assert!(allowed.resolve(name).await.is_ok());
    }
}
