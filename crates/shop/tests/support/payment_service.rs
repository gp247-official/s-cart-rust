//! A fake external payment service (P2) behind the framework's HTTP fake: it checks the `v1` signature of every call,
//! answers `/payment/collect` and `/payment/refund` as `payment_v1.openapi.yaml` says, signs its answers, and keeps
//! the bodies it received.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-gateway-capability

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::plugin_manager::application::service_records::save_secret;
use gp247_core::plugin_manager::application::service_signature::{
    HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP, SignedParts, response_method, sign, verify,
};
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use serde_json::{Value, json};

/// Shared key of the fake service.
pub const SECRET: &str = "fake-payment-service-key-0123456789abcdef";
/// Base URL of the fake service.
pub const BASE: &str = "https://pay.example/gp247";

/// What the fake service received and how it answers.
#[derive(Debug, Default)]
pub struct FakePaymentService {
    /// Bodies received, with their path.
    pub received: Mutex<Vec<(String, Value)>>,
    /// Status of the operations (200 by default).
    pub status: AtomicU16,
}

impl FakePaymentService {
    /// A service answering 200.
    pub fn new() -> Arc<Self> {
        let service = Arc::new(Self::default());
        service.status.store(200, Ordering::SeqCst);
        service
    }

    /// Bodies received on `path`.
    pub fn bodies(&self, path: &str) -> Vec<Value> {
        self.received
            .lock()
            .map(|r| {
                r.iter()
                    .filter(|(p, _)| p.ends_with(path))
                    .map(|(_, b)| b.clone())
                    .collect()
            })
            .unwrap_or_default()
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
fn signed_correctly(request: &Request) -> bool {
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
    verify(SECRET, signature, &parts).is_ok()
}

/// A signed JSON answer.
fn answer(request: &Request, status: u16, body: &Value) -> FakeResponse {
    let text = body.to_string();
    let nonce = request.header(HEADER_NONCE).unwrap_or_default().to_string();
    let timestamp = laravel::now().timestamp().as_second();
    let signature = sign(
        SECRET,
        &SignedParts {
            method: &response_method(status),
            path_and_query: &path_and_query(request.url()),
            timestamp,
            nonce: &nonce,
            body: text.as_bytes(),
        },
    );
    client::response()
        .status(status)
        .body(text)
        .header("content-type", "application/json")
        .header(HEADER_TIMESTAMP, &timestamp.to_string())
        .header(HEADER_NONCE, &nonce)
        .header(HEADER_SIGNATURE, &signature)
}

/// Fakes the HTTP client with `service` answering at [`BASE`].
pub fn fake(service: &Arc<FakePaymentService>) -> HttpFake {
    let state = Arc::clone(service);
    client::fake()
        .with("pay.example/gp247/*", move |request: &Request| {
            if !signed_correctly(request) {
                return answer(request, 401, &json!({ "error": "signature" }));
            }
            let path = path_and_query(request.url());
            let body = request.data();
            if let Ok(mut received) = state.received.lock() {
                received.push((path.clone(), body.clone()));
            }
            let status = state.status.load(Ordering::SeqCst);
            if status != 200 {
                return answer(request, status, &json!({ "error": { "code": "declined" } }));
            }
            if path.ends_with("/payment/collect") {
                let session = format!("cs_{}", body["request_id"]);
                answer(request, 200, &json!({ "redirect_url": format!("https://pay.example/checkout/{session}"), "session_ref": session }))
            } else if path.ends_with("/payment/refund") {
                answer(request, 200, &json!({ "refund_ref": format!("re_{}", body["idempotency_key"].as_str().unwrap_or_default()), "completed": true }))
            } else {
                answer(request, 404, &json!({}))
            }
        })
        .prevent_stray_requests()
}

/// Stores the shared key of service `key` (the application needs `GP247_SECRET_KEY`).
pub async fn shared_key(key: &str) {
    let repository = laravel::resolve::<CoreConfigRepository>()
        .await
        .expect("config repository");
    let sealed = repository.seal(SECRET).expect("secret key configured");
    save_secret(key, &sealed).await.expect("shared key saved");
    repository
        .invalidate(&gp247_core::kernel::store_id::StoreId::global())
        .await
        .expect("config cache");
}

/// Name of the fake service, as its manifest gives it.
pub const SERVICE_NAME: &str = "Cloud Pay";

/// Manifest of the payment service `key`, which collects and refunds.
pub fn manifest(key: &str) -> Value {
    json!({
        "manifestVersion": 1,
        "platforms": ["rust"],
        "tier": "service",
        "configGroup": "Plugins",
        "configKey": key,
        "configCode": "Payment",
        "name": SERVICE_NAME,
        "version": "1.0.0",
        "requireCore": [],
        "capabilities": [{ "name": "payment", "version": 1, "features": ["collect", "refund"] }],
        "permissions": [],
    })
}
