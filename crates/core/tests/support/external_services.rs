//! A fake external service (P2) behind the framework's HTTP fake: it checks the `v1` signature of every request
//! and signs its answers, serves `/manifest`, `/health` and `/greeting/check`, and can be told to fail its health.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration

#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gp247_core::plugin_manager::application::capabilities::{Capability, declared_providers, register_service_adapter};
use gp247_core::plugin_manager::application::kinds::KindFuture;
use gp247_core::plugin_manager::application::service_client::ServiceCall;
use gp247_core::plugin_manager::application::service_handle::ServiceHandle;
use gp247_core::plugin_manager::application::service_signature::{
    HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP, SignedParts, response_method, sign, verify,
};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Shared key of the fake services.
pub const SECRET: &str = "fake-service-shared-key-0123456789abcdef";
/// Base URL of the fake service.
pub const BASE: &str = "https://svc.example/gp247";

/// A capability only the tests have: the core itself takes no external service for the capabilities it owns.
pub struct GreetingCapability;

/// A provider of [`GreetingCapability`].
pub trait Greeter: Send + Sync {
    /// Whether the provider greets `name`.
    fn greets<'a>(&'a self, name: &'a str) -> KindFuture<'a, bool>;
}

impl Capability for GreetingCapability {
    const NAME: &'static str = "greeting";
    const VERSION: u32 = 1;
    type Provider = dyn Greeter;
}

/// A greeter behind an external service.
struct ServiceGreeter(ServiceHandle);

impl Greeter for ServiceGreeter {
    fn greets<'a>(&'a self, name: &'a str) -> KindFuture<'a, bool> {
        Box::pin(async move {
            let call = ServiceCall::post("/greeting/check", json!({ "response": name })).timeout_ms(3000);
            self.0
                .call(call)
                .await
                .is_ok_and(|answer| answer.body["success"] == true)
        })
    }
}

/// The crate owning [`GreetingCapability`], as the shop owns payment and shipping.
struct GreetingCrate;

impl ServiceProvider for GreetingCrate {
    fn config(&self, config: &mut Config, _env: &Env) {
        register_service_adapter::<GreetingCapability>(config, Arc::new(|handle| Arc::new(ServiceGreeter(handle))));
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(declared_providers::<GreetingCapability>(app.config()));
    }
}

/// Extension test application with a crate taking services and a configuration secret key (service keys are configuration secrets).
pub fn configure() -> ApplicationBuilder {
    static KEY: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::Aes256Gcm));
    super::extension_packages::configure()
        .with_providers(|providers| {
            providers.add(GreetingCrate);
        })
        .with_env("GP247_SECRET_KEY", KEY.as_str())
}

/// Creates one isolated application per test.
pub fn create() -> Application {
    configure().create()
}

/// Manifest of a service `key` at `version` providing `capabilities` with `permissions`.
pub fn manifest(key: &str, version: &str, capabilities: Value, permissions: Value) -> Value {
    json!({
        "manifestVersion": 1,
        "platforms": ["rust"],
        "tier": "service",
        "configGroup": "Plugins",
        "configKey": key,
        "configCode": "Other",
        "name": key,
        "version": version,
        "requireCore": [],
        "capabilities": capabilities,
        "permissions": permissions,
    })
}

/// What the fake service does.
#[derive(Debug)]
pub struct FakeService {
    /// Manifest served.
    pub manifest: Mutex<Value>,
    /// Health answers `503` while set.
    pub failing: AtomicBool,
    /// Status of `/greeting/check` (200 by default).
    pub greeting_status: AtomicU16,
    /// Requests that arrived with a bad signature.
    pub bad_signatures: AtomicU16,
    /// Sign answers (unset: answers are unsigned).
    pub signs: AtomicBool,
    /// The only shared key it takes now, and signs with ([`SECRET`] at first).
    pub secret: Mutex<String>,
}

impl FakeService {
    /// A healthy service serving `manifest`.
    pub fn new(manifest: Value) -> Arc<Self> {
        Arc::new(Self {
            manifest: Mutex::new(manifest),
            failing: AtomicBool::new(false),
            greeting_status: AtomicU16::new(200),
            bad_signatures: AtomicU16::new(0),
            signs: AtomicBool::new(true),
            secret: Mutex::new(SECRET.to_owned()),
        })
    }

    /// Serves another manifest from now on.
    pub fn serve(&self, manifest: Value) {
        *self.manifest.lock().expect("manifest") = manifest;
    }

    /// Takes only `secret` from now on.
    pub fn take_key(&self, secret: &str) {
        secret.clone_into(&mut self.secret.lock().expect("secret"));
    }
}

/// Path and query of a full URL.
fn path_and_query(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    after_scheme
        .find('/')
        .map_or_else(|| "/".to_string(), |at| after_scheme[at..].to_string())
}

/// Whether `request` carries a valid `v1` signature made with [`SECRET`].
pub fn signed_correctly(request: &Request) -> bool {
    signed_with(SECRET, request)
}

/// Whether `request` carries a valid `v1` signature made with `secret`.
fn signed_with(secret: &str, request: &Request) -> bool {
    let (Some(timestamp), Some(nonce), Some(signature)) = (
        request.header(HEADER_TIMESTAMP),
        request.header(HEADER_NONCE),
        request.header(HEADER_SIGNATURE),
    ) else {
        return false;
    };
    let Ok(timestamp) = timestamp.parse::<i64>() else {
        return false;
    };
    let parts = SignedParts {
        method: request.method().as_str(),
        path_and_query: &path_and_query(request.url()),
        timestamp,
        nonce,
        body: request.body(),
    };
    verify(secret, signature, &parts).is_ok()
}

/// The headers signing, at `timestamp`, an answer of `status` with `body` to the request for `path_and_query` that
/// carried `nonce`, made with `secret`.
fn signature_headers(
    secret: &str,
    status: u16,
    path_and_query: &str,
    timestamp: i64,
    nonce: &str,
    body: &[u8],
) -> [(&'static str, String); 3] {
    let signature = sign(
        secret,
        &SignedParts {
            method: &response_method(status),
            path_and_query,
            timestamp,
            nonce,
            body,
        },
    );
    [
        (HEADER_TIMESTAMP, timestamp.to_string()),
        (HEADER_NONCE, nonce.to_string()),
        (HEADER_SIGNATURE, signature),
    ]
}

/// A signed JSON answer to `request`.
fn answer(service: &FakeService, request: &Request, status: u16, body: &Value) -> FakeResponse {
    let text = body.to_string();
    let mut response = client::response()
        .status(status)
        .body(text.clone())
        .header("content-type", "application/json");
    if service.signs.load(Ordering::SeqCst) {
        let nonce = request.header(HEADER_NONCE).unwrap_or_default();
        let timestamp = laravel::now().timestamp().as_second();
        let path = path_and_query(request.url());
        let secret = service.secret.lock().expect("secret").clone();
        for (name, value) in signature_headers(&secret, status, &path, timestamp, nonce, text.as_bytes()) {
            response = response.header(name, &value);
        }
    }
    response
}

/// Fakes the HTTP client with `service` answering at [`BASE`]; every other request fails.
pub fn fake(service: &Arc<FakeService>) -> HttpFake {
    let state = Arc::clone(service);
    client::fake()
        .with("svc.example/gp247/*", move |request: &Request| {
            let secret = state.secret.lock().expect("secret").clone();
            if !signed_with(&secret, request) {
                state.bad_signatures.fetch_add(1, Ordering::SeqCst);
                return answer(&state, request, 401, &json!({ "error": "signature" }));
            }
            let path = path_and_query(request.url());
            if path.ends_with("/manifest") {
                let manifest = state.manifest.lock().expect("manifest").clone();
                answer(&state, request, 200, &manifest)
            } else if path.ends_with("/health") {
                if state.failing.load(Ordering::SeqCst) {
                    answer(&state, request, 503, &json!({ "status": "down" }))
                } else {
                    let version = state.manifest.lock().expect("manifest")["version"].clone();
                    answer(&state, request, 200, &json!({ "status": "ok", "version": version }))
                }
            } else if path.ends_with("/greeting/check") {
                let status = state.greeting_status.load(Ordering::SeqCst);
                let success = request.data()["response"] == "42";
                answer(&state, request, status, &json!({ "success": success }))
            } else {
                answer(&state, request, 404, &json!({}))
            }
        })
        .prevent_stray_requests()
}

/// A greeting service `key` at version `version` of its manifest.
pub fn greeting_service(key: &str, version: &str) -> Value {
    manifest(
        key,
        version,
        json!([{ "name": "greeting", "version": 1 }]),
        json!(["service.webhook"]),
    )
}

/// How a [`LocalService`] sends its answer: the headers at once, then the body piece by piece.
#[derive(Debug, Clone)]
pub struct Delivery {
    /// Status of the answer.
    pub status: u16,
    /// Body of the answer.
    pub body: String,
    /// Bytes sent at a time.
    pub piece: usize,
    /// Wait before each piece.
    pub pause: Duration,
    /// Announce the size in `Content-Length` (unset: the body ends when the connection closes).
    pub declares_length: bool,
}

/// A service on a real local port: the framework's fake answers at once, so it cannot show how long a call waits
/// for a body. It signs its answers like [`FakeService`].
pub struct LocalService {
    address: SocketAddr,
    calls: Arc<AtomicU16>,
}

impl LocalService {
    /// Listens on a free local port and answers every request as `delivery` says.
    pub async fn start(delivery: Delivery) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind local service");
        let address = listener.local_addr().expect("local service address");
        let calls = Arc::new(AtomicU16::new(0));
        let counter = Arc::clone(&calls);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                counter.fetch_add(1, Ordering::SeqCst);
                let delivery = delivery.clone();
                // WHY the outcome is dropped: a client that gives up closes the connection in the middle of the body.
                tokio::spawn(async move { deliver(stream, &delivery).await.ok() });
            }
        });
        Self { address, calls }
    }

    /// Base URL of the service.
    pub fn base(&self) -> String {
        format!("http://{}", self.address)
    }

    /// Requests received so far.
    pub fn calls(&self) -> u16 {
        self.calls.load(Ordering::SeqCst)
    }
}

/// Reads one request without a body from `stream` and answers it as `delivery` says.
async fn deliver(mut stream: TcpStream, delivery: &Delivery) -> std::io::Result<()> {
    let mut received = Vec::new();
    while !received.windows(4).any(|end| end == b"\r\n\r\n") {
        if stream.read_buf(&mut received).await? == 0 {
            return Ok(());
        }
    }
    let request = String::from_utf8_lossy(&received).into_owned();
    let path = request.split(' ').nth(1).unwrap_or_default();
    let nonce = request
        .lines()
        .filter_map(|line| line.split_once(": "))
        .find(|(name, _)| name.eq_ignore_ascii_case(HEADER_NONCE))
        .map_or("", |(_, value)| value);
    let body = delivery.body.as_bytes();
    let mut head = format!(
        "HTTP/1.1 {} Answer\r\ncontent-type: application/json\r\nconnection: close\r\n",
        delivery.status
    );
    if delivery.declares_length {
        head += &format!("content-length: {}\r\n", body.len());
    }
    // WHY the system clock: the server's tasks run outside the application, where `laravel::now()` panics.
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.as_secs().cast_signed());
    for (name, value) in signature_headers(SECRET, delivery.status, path, timestamp, nonce, body) {
        head += &format!("{name}: {value}\r\n");
    }
    stream.write_all(format!("{head}\r\n").as_bytes()).await?;
    for piece in body.chunks(delivery.piece) {
        tokio::time::sleep(delivery.pause).await;
        stream.write_all(piece).await?;
    }
    stream.shutdown().await
}

/// A server on a free local port that listens to the first message of one TLS connection and hangs up: its base URL and
/// that message, which names the protocols the client offers.
pub async fn tls_greeting() -> (String, tokio::task::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind local server");
    let base = format!("https://{}", listener.local_addr().expect("local server address"));
    let greeting = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("a client");
        let mut header = [0_u8; 5];
        stream.read_exact(&mut header).await.expect("the header of the message");
        let mut message = vec![0; usize::from(u16::from_be_bytes([header[3], header[4]]))];
        stream.read_exact(&mut message).await.expect("the message");
        message
    });
    (base, greeting)
}

/// Fails unless `greeting` offers HTTP/1.1 and not HTTP/2 (each name follows its length, RFC 7301).
pub fn assert_offers_only_http_1(greeting: &[u8]) {
    let offers = |name: &[u8]| greeting.windows(name.len()).any(|bytes| bytes == name);
    assert!(offers(b"\x08http/1.1"), "HTTP/1.1 is offered");
    assert!(!offers(b"\x02h2"), "HTTP/2 is not offered");
}
