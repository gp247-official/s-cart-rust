//! A fake external shipping service (P2) behind the framework's HTTP fake: it checks the `v1` signature of every
//! request, signs its answers and serves the `shipping_v1` operations; it can be told to fail its quotes. The test
//! application also runs one core-owned carrier, so a quote has another carrier when the service fails.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-external-adapter

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gp247_core::CoreServiceProvider;
use gp247_core::plugin_manager::application::capabilities::{ProviderOwner, RegisteredProvider, register_provider};
use gp247_core::plugin_manager::application::lifecycle_services::ServiceRegistration;
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::application::service_signature::{
    HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP, SignedParts, response_method, sign, verify,
};
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::extensions::{lifecycle, scratch_dir};
use gp247_shop::ShopServiceProvider;
use gp247_shop::shipping::{
    Money, ProviderFuture, RateRequest, RateResult, ShippingCapability, ShippingProvider, ShippingRate,
};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// Shared key of the fake service.
pub const SECRET: &str = "fake-shipping-shared-key-0123456789abcd";
/// Base URL of the fake service.
pub const BASE: &str = "https://ship.example/gp247";
/// Key of the fake service.
pub const SERVICE: &str = "ShipCloud";
/// Provider id the core gives it.
pub const SERVICE_ID: &str = "svc:ShipCloud";
/// The core-owned carrier of this application.
pub const LOCAL: &str = "LocalFlat";

/// What the fake service does.
#[derive(Debug, Default)]
pub struct FakeShipping {
    /// Quotes answer `503` while set.
    pub failing: AtomicBool,
    /// Operation paths received, in order.
    pub calls: Mutex<Vec<String>>,
    /// Path and JSON body of the operations received, in order.
    pub bodies: Mutex<Vec<(String, Value)>>,
    /// Amount (USD) quoted instead of `1.5`.
    pub amount: Mutex<Option<&'static str>>,
    /// Currency quoted instead of `USD`.
    pub currency: Mutex<Option<String>>,
    /// Tracking number of the bookings instead of `CLOUD-<reference>`.
    pub tracking: Mutex<Option<String>>,
    /// Operations refused with this error code and message, by the end of their path.
    pub refused: Mutex<Vec<(&'static str, String)>>,
}

impl FakeShipping {
    /// The error text of the operation at `path` when it is refused.
    fn refusal(&self, path: &str) -> Option<String> {
        let refused = self.refused.lock().ok()?;
        let found = refused.iter().find(|(operation, _)| path.ends_with(operation));
        found.map(|(_, text)| text.clone())
    }

    /// JSON body of the last request to the operation whose path ends with `operation`.
    pub fn last_body(&self, operation: &str) -> Value {
        let bodies = self.bodies.lock().expect("bodies");
        let found = bodies.iter().rev().find(|(path, _)| path.ends_with(operation));
        found.map(|(_, body)| body.clone()).unwrap_or_default()
    }
}

/// Manifest of the service with `features`.
pub fn manifest(features: &[&str]) -> Value {
    json!({
        "manifestVersion": 1,
        "platforms": ["rust"],
        "tier": "service",
        "configGroup": "Plugins",
        "configKey": SERVICE,
        "configCode": "Shipping",
        "name": SERVICE,
        "version": "1.0.0",
        "requireCore": [],
        "capabilities": [{ "name": "shipping", "version": 1, "features": features }],
        "permissions": ["service.webhook"],
    })
}

/// A carrier owned by the core (always on).
struct LocalCarrier;

impl ShippingProvider for LocalCarrier {
    fn rates<'a>(&'a self, _request: &'a RateRequest) -> ProviderFuture<'a, RateResult> {
        Box::pin(async {
            Ok(RateResult {
                rates: vec![ShippingRate {
                    service_code: String::new(),
                    title: "Local".into(),
                    amount: Money::parse("25000", "VND"),
                    eta_min_days: None,
                    eta_max_days: None,
                    expires_at: None,
                    meta: Default::default(),
                }],
                errors: Vec::new(),
            })
        })
    }
}

/// Registers the core-owned carrier.
pub struct LocalCarriers;

impl ServiceProvider for LocalCarriers {
    fn config(&self, config: &mut Config, _env: &Env) {
        register_provider(
            config,
            RegisteredProvider::<ShippingCapability> {
                id: LOCAL.into(),
                owner: ProviderOwner::Core,
                spec_version: 1,
                order: 0,
                provider: Arc::new(LocalCarrier),
            },
        )
        .expect("local carrier registers");
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The external-service test application (plugin storage in a scratch directory, a secret key for service keys).
pub fn configure() -> ApplicationBuilder {
    static KEY: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::Aes256Gcm));
    let root = scratch_dir("gp247-shop-shipping-services");
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(LocalCarriers);
            providers.add(ShopServiceProvider);
        })
        .with_env(
            "GP247_PLUGIN_STORAGE",
            root.join("plugins").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_EXTENSION_STAGING",
            root.join(".staging").to_string_lossy().into_owned(),
        )
        .with_env("GP247_SECRET_KEY", KEY.as_str());
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

/// Creates the external-service test application.
pub fn create() -> Application {
    configure().create()
}

/// Registers and approves the fake service.
pub async fn registered() {
    let lifecycle = lifecycle().await;
    let staged = lifecycle
        .register_service(
            &ServiceRegistration {
                base_url: BASE.to_string(),
                secret: SECRET.to_string(),
                allow_private_network: false,
            },
            &Actor::cli(),
        )
        .await
        .expect("register");
    lifecycle
        .approve(ExtensionGroup::Plugins, SERVICE, &staged.hash, &Actor::cli())
        .await
        .expect("approve");
}

/// Path and query of a full URL.
fn path_and_query(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    after_scheme
        .find('/')
        .map_or_else(|| "/".to_string(), |at| after_scheme[at..].to_string())
}

/// Whether `request` carries a valid `v1` signature.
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

/// Fakes the HTTP client with the service at [`BASE`] declaring `features`.
pub fn fake(service: &Arc<FakeShipping>, features: &'static [&'static str]) -> HttpFake {
    let state = Arc::clone(service);
    client::fake()
        .with("ship.example/gp247/*", move |request: &Request| {
            if !signed_correctly(request) {
                return answer(request, 401, &json!({ "error": "signature" }));
            }
            let path = path_and_query(request.url());
            if let Ok(mut calls) = state.calls.lock() {
                calls.push(path.clone());
            }
            let data = request.data();
            if let Ok(mut bodies) = state.bodies.lock() {
                bodies.push((path.clone(), serde_json::from_slice(request.body()).unwrap_or_default()));
            }
            if path.ends_with("/manifest") {
                answer(request, 200, &manifest(features))
            } else if path.ends_with("/health") {
                answer(request, 200, &json!({ "status": "ok", "version": "1.0.0" }))
            } else if let Some(text) = state.refusal(&path) {
                answer(request, 200, &json!({ "error": { "code": text, "message": text } }))
            } else if path.ends_with("/shipping/rates") {
                if state.failing.load(Ordering::SeqCst) {
                    return answer(request, 503, &json!({}));
                }
                let amount = state.amount.lock().ok().and_then(|a| *a).unwrap_or("1.5");
                let currency = state.currency.lock().ok().and_then(|c| c.clone());
                let currency = currency.unwrap_or_else(|| "USD".into());
                answer(
                    request,
                    200,
                    &json!({ "rates": [{ "service_code": "", "title": "Cloud", "amount": { "amount": amount, "currency": currency } }] }),
                )
            } else if path.ends_with("/shipping/shipments/form-fields") {
                answer(request, 200, &json!({ "fields": [] }))
            } else if path.ends_with("/shipping/shipments/cancel") {
                answer(request, 200, &json!({ "cancelled": true }))
            } else if path.ends_with("/shipping/shipments/document") {
                answer(request, 200, &json!({ "content_base64": "JVBERi10ZXN0", "mime": "application/pdf" }))
            } else if path.ends_with("/shipping/shipments/track") {
                let tracking = data["tracking_number"].as_str().unwrap_or_default().to_string();
                // WHY: newer than the booking, so the event moves the shipment.
                let at = laravel::now().timestamp().as_second() + 60;
                answer(
                    request,
                    200,
                    &json!({ "events": [{ "tracking_number": tracking, "status": "delivered", "provider_status": "done", "occurred_at": at }] }),
                )
            } else if path.ends_with("/shipping/shipments") {
                let reference = data["booking_reference"].as_str().unwrap_or_default().to_string();
                let tracking = state.tracking.lock().ok().and_then(|t| t.clone());
                let tracking = tracking.unwrap_or_else(|| format!("CLOUD-{reference}"));
                answer(
                    request,
                    200,
                    &json!({ "tracking_number": tracking, "status": "pending", "fee": { "amount": "1.2", "currency": "USD" } }),
                )
            } else {
                answer(request, 404, &json!({}))
            }
        })
        .prevent_stray_requests()
}
