//! Feature-Test: calls between the core and an external service are signed both ways and cannot be replayed:
//! a service calls the core back only with a fresh, correct signature it never used before, and only for a
//! capability it was approved for; everything else is refused before any work starts.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-inbound-service-webhook
// @aidlc-adr ADR-plugin-manager-external-service-client

mod support;

use std::time::{Duration, Instant};

use gp247_core::plugin_manager::application::lifecycle_services::ServiceRegistration;
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::application::service_client::{
    ExternalServiceClient, MAX_RESPONSE_BYTES, ServiceCall, ServiceCallError, ServiceResponse, ServiceTarget,
};
use gp247_core::plugin_manager::application::service_signature::{SignedParts, sign};
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::plugin_manager::infrastructure::webhook::DispatchServiceWebhook;
use gp247_core::testing::assert_test_database;
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;
use support::extension_packages::{log_of, service};
use support::external_services::{
    BASE, Delivery, FakeService, LocalService, SECRET, assert_offers_only_http_1, create, fake, greeting_service,
    manifest, tls_greeting,
};

/// Path of the webhook of `GreetingCloud`.
const HOOK: &str = "/ext/GreetingCloud/webhook";

/// Registers and approves the fake service built from `body`.
async fn approved(body: serde_json::Value) -> std::sync::Arc<FakeService> {
    let svc = FakeService::new(body);
    let http = fake(&svc);
    let lifecycle = service().await;
    let staged = lifecycle
        .register_service(
            &ServiceRegistration {
                base_url: BASE.into(),
                secret: SECRET.into(),
                allow_private_network: false,
            },
            &Actor::cli(),
        )
        .await
        .expect("register");
    lifecycle
        .approve(ExtensionGroup::Plugins, &staged.key, &staged.hash, &Actor::cli())
        .await
        .expect("approve");
    drop(http);
    svc
}

/// Signature headers of a webhook `body` sent at `timestamp` with `nonce`, signed with `secret`.
fn signed(secret: &str, body: &str, timestamp: i64, nonce: &str) -> [(&'static str, String); 4] {
    let signature = sign(
        secret,
        &SignedParts {
            method: "POST",
            path_and_query: HOOK,
            timestamp,
            nonce,
            body: body.as_bytes(),
        },
    );
    [
        ("x-gp247-service", "GreetingCloud".to_string()),
        ("x-gp247-timestamp", timestamp.to_string()),
        ("x-gp247-nonce", nonce.to_string()),
        ("x-gp247-signature", signature),
    ]
}

/// Sends `body` to the webhook with `headers`.
async fn post(app: &Application, body: &str, headers: &[(&'static str, String)]) -> TestResponse {
    let mut request = app.post(HOOK).header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(name, value);
    }
    request.body(body.to_string()).await
}

/// A fresh, correctly signed message about an approved capability is accepted and queued; sending it again is a
/// replay and is refused.
#[laravel::test(app = create)]
async fn a_signed_callback_is_accepted_once_and_a_replay_is_refused(app: Application) {
    assert_test_database().await;
    approved(greeting_service("GreetingCloud", "1.0.0")).await;
    let queue = queue::fake();
    let body = json!({ "capability": "greeting", "event": "solved", "data": { "id": 7 } }).to_string();
    let now = laravel::now().timestamp().as_second();
    let headers = signed(SECRET, &body, now, "0123456789abcdef0123456789abcdef");

    post(&app, &body, &headers).await.assert_accepted();
    queue.assert_pushed_where::<DispatchServiceWebhook>(|job| {
        job.key == "GreetingCloud" && job.capability == "greeting" && job.event == "solved"
    });

    post(&app, &body, &headers).await.assert_unauthorized();
    queue.assert_pushed_times::<DispatchServiceWebhook>(1);
}

/// Missing, wrong and expired signatures are refused with `401`, and the refusals are logged once per minute.
#[laravel::test(app = create)]
async fn unsigned_forged_or_stale_callbacks_are_refused(app: Application) {
    assert_test_database().await;
    approved(greeting_service("GreetingCloud", "1.0.0")).await;
    let queue = queue::fake();
    let body = json!({ "capability": "greeting", "event": "solved", "data": {} }).to_string();
    let now = laravel::now().timestamp().as_second();

    post(&app, &body, &[("x-gp247-service", "GreetingCloud".into())])
        .await
        .assert_unauthorized();
    let forged = signed(
        "someone-else-key-0123456789abcdef0123",
        &body,
        now,
        "11111111111111111111111111111111",
    );
    post(&app, &body, &forged).await.assert_unauthorized();
    let stale = signed(SECRET, &body, now - 301, "22222222222222222222222222222222");
    post(&app, &body, &stale).await.assert_unauthorized();
    let tampered = signed(SECRET, &body, now, "33333333333333333333333333333333");
    post(&app, &body.replace("solved", "paid"), &tampered)
        .await
        .assert_unauthorized();

    queue.assert_nothing_pushed();
    let refusals = log_of("GreetingCloud")
        .await
        .into_iter()
        .filter(|(action, _, _)| action == "webhook_rejected")
        .count();
    assert_eq!(refusals, 1, "refusals are logged once per minute");
}

/// A service that was not approved to call back and an unknown service are refused before any work.
#[laravel::test(app = create)]
async fn callbacks_from_unknown_services_or_without_the_callback_permission_are_refused(app: Application) {
    assert_test_database().await;
    approved(manifest(
        "GreetingCloud",
        "1.0.0",
        json!([{ "name": "greeting", "version": 1 }]),
        json!([]),
    ))
    .await;
    let queue = queue::fake();
    let body = json!({ "capability": "greeting", "event": "solved", "data": {} }).to_string();
    let now = laravel::now().timestamp().as_second();
    let headers = signed(SECRET, &body, now, "44444444444444444444444444444444");
    post(&app, &body, &headers).await.assert_not_found();
    app.post("/ext/Nobody/webhook").body("{}").await.assert_not_found();
    queue.assert_nothing_pushed();
}

/// An approved service calling back about a capability it does not provide is refused with `422`.
#[laravel::test(app = create)]
async fn a_callback_about_an_unapproved_capability_is_refused(app: Application) {
    assert_test_database().await;
    approved(greeting_service("GreetingCloud", "1.0.0")).await;
    let queue = queue::fake();
    let body = json!({ "capability": "payment", "event": "paid", "data": {} }).to_string();
    let now = laravel::now().timestamp().as_second();
    let headers = signed(SECRET, &body, now, "55555555555555555555555555555555");
    post(&app, &body, &headers).await.assert_status(422);
    queue.assert_nothing_pushed();
}

/// Every request the core sends a service carries a `v1` signature, and a retried request is signed again
/// with a new nonce.
#[laravel::test(app = create)]
async fn every_call_to_a_service_is_signed_with_a_fresh_nonce(_app: Application) {
    assert_test_database().await;
    let svc = approved(greeting_service("GreetingCloud", "1.0.0")).await;
    let http = fake(&svc);
    svc.greeting_status.store(503, std::sync::atomic::Ordering::SeqCst);
    let client = laravel::resolve::<ExternalServiceClient>().await.expect("client");
    let target = ServiceTarget::new("GreetingCloud", BASE, false, SECRET.to_string());
    let call = ServiceCall::get("/greeting/check").timeout_ms(5000);
    assert_eq!(
        client.send(&target, &call).await,
        Err(ServiceCallError::Status(503)),
        "a failing service answers its error after the retries"
    );
    let nonces: Vec<String> = http
        .sent()
        .iter()
        .filter(|r| r.url().ends_with("/greeting/check"))
        .map(|r| {
            assert!(support::external_services::signed_correctly(r), "signed");
            r.header("x-gp247-nonce").unwrap_or_default().to_string()
        })
        .collect();
    assert_eq!(nonces.len(), 3, "an idempotent call is tried three times: {nonces:?}");
    let mut unique = nonces.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), nonces.len(), "each attempt has its own nonce");
}

/// Sends an idempotent call limited to `limit_ms` to the service at `base`, allowed on the private network.
async fn call_local(base: String, limit_ms: u64) -> Result<ServiceResponse, ServiceCallError> {
    let client = laravel::resolve::<ExternalServiceClient>().await.expect("client");
    let target = ServiceTarget::new("GreetingCloud", base, true, SECRET.to_string());
    client
        .send(&target, &ServiceCall::get("/health").timeout_ms(limit_ms))
        .await
}

/// A service that sends its headers at once and then drips its body holds the call no longer
/// than its time limit, and the call counts as unanswered.
#[laravel::test(app = create)]
async fn a_service_dripping_its_answer_cannot_hold_the_call_past_its_time_limit(_app: Application) {
    for status in [200, 503] {
        let service = LocalService::start(Delivery {
            status,
            body: json!({ "status": "ok", "filler": "0123456789012345678901234567890" }).to_string(),
            piece: 1,
            pause: Duration::from_millis(100),
            declares_length: true,
        })
        .await;
        let started = Instant::now();
        let outcome = call_local(service.base(), 600).await;
        let took = started.elapsed();
        assert_eq!(
            outcome,
            Err(ServiceCallError::Unreachable),
            "status {status}, after {took:?}"
        );
        assert!(
            (Duration::from_millis(500)..Duration::from_millis(2000)).contains(&took),
            "status {status}: a call limited to 600 ms took {took:?}"
        );
        assert_eq!(service.calls(), 1, "no time is left for another attempt");
    }
}

/// A service that is not running is unanswered, however many attempts the call allows, within its time limit.
#[laravel::test(app = create)]
async fn a_call_to_a_service_that_is_not_running_is_unanswered_within_its_time_limit(_app: Application) {
    let free = std::net::TcpListener::bind("127.0.0.1:0").expect("free port");
    let base = format!("http://{}", free.local_addr().expect("free address"));
    drop(free);
    let started = Instant::now();
    assert_eq!(call_local(base, 800).await, Err(ServiceCallError::Unreachable));
    let took = started.elapsed();
    assert!(
        took < Duration::from_millis(2500),
        "a call limited to 800 ms took {took:?}"
    );
}

/// An answer that arrives in several pieces within the time limit is put together and trusted.
#[laravel::test(app = create)]
async fn an_answer_sent_in_pieces_within_the_time_limit_is_accepted(_app: Application) {
    let body = json!({ "status": "ok", "version": "1.0.0" });
    let service = LocalService::start(Delivery {
        status: 200,
        body: body.to_string(),
        piece: 10,
        pause: Duration::from_millis(50),
        declares_length: true,
    })
    .await;
    assert_eq!(
        call_local(service.base(), 10_000).await,
        Ok(ServiceResponse { status: 200, body })
    );
}

/// An answer larger than the limit is refused whether or not the service announces its size.
#[laravel::test(app = create)]
async fn an_answer_over_the_size_limit_is_refused(_app: Application) {
    for declares_length in [true, false] {
        let service = LocalService::start(Delivery {
            status: 200,
            body: json!("x".repeat(MAX_RESPONSE_BYTES)).to_string(),
            piece: 64 * 1024,
            pause: Duration::ZERO,
            declares_length,
        })
        .await;
        assert_eq!(
            call_local(service.base(), 10_000).await,
            Err(ServiceCallError::BadResponse),
            "announced: {declares_length}"
        );
    }
}

/// Services are asked over HTTP/1.1, the protocol the limits above are checked on: with HTTP/2 a call that ran out of time
/// would leave its connection open, and the next call would wait on it again.
#[laravel::test(app = create)]
async fn a_service_is_asked_over_http_1(_app: Application) {
    let (base, greeting) = tls_greeting().await;
    assert_eq!(call_local(base, 5_000).await, Err(ServiceCallError::Unreachable));
    assert_offers_only_http_1(&greeting.await.expect("a greeting"));
}

/// Shared vector of the `v1` signature (canonical copy in the S-Cart PHP docs `design-artifacts/test-vectors/`).
const SIGNATURE_VECTOR: &str = include_str!("vectors/plugin-manager_service-signature.json");

/// Every row of the shared vector gives the same string to sign and signature, and verifies.
// @aidlc-adr ADR-compat-foundation-cross-platform-test-vectors
#[test]
fn the_signature_matches_the_shared_vector() {
    use gp247_core::plugin_manager::application::service_signature::{string_to_sign, verify};
    let vector: serde_json::Value = serde_json::from_str(SIGNATURE_VECTOR).expect("vector");
    for case in vector["cases"].as_array().expect("cases") {
        let input = &case["input"];
        let parts = SignedParts {
            method: input["method"].as_str().expect("method"),
            path_and_query: input["path_and_query"].as_str().expect("path"),
            timestamp: input["timestamp"].as_i64().expect("timestamp"),
            nonce: input["nonce"].as_str().expect("nonce"),
            body: input["body"].as_str().expect("body").as_bytes(),
        };
        let secret = input["secret"].as_str().expect("secret");
        assert_eq!(
            string_to_sign(&parts),
            case["expected"]["string_to_sign"],
            "{}",
            case["name"]
        );
        assert_eq!(sign(secret, &parts), case["expected"]["signature"], "{}", case["name"]);
        let signature = case["expected"]["signature"].as_str().expect("signature");
        assert!(verify(secret, signature, &parts).is_ok(), "{}", case["name"]);
    }
}

/// The shipped vector is the canonical one (where the PHP docs are present).
#[test]
fn the_shipped_signature_vector_matches_the_canonical_php_copy() {
    let canonical = std::env::var_os("GP247_PHP_SPEC_DIR")
        .map(|dir| std::path::PathBuf::from(dir).join("design-artifacts/test-vectors"))
        .or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .map(|dir| dir.join("s-cart/aidlc-docs/design-artifacts/test-vectors"))
                .find(|dir| dir.is_dir())
        });
    let Some(canonical) = canonical else {
        // WHY pass: a public clone has no PHP docs; the check runs wherever the canonical copy is present.
        eprintln!("canonical vectors not found — copy check not run");
        return;
    };
    let theirs = std::fs::read(canonical.join("plugin-manager_service-signature.json")).unwrap_or_default();
    assert!(
        !theirs.is_empty() && theirs == SIGNATURE_VECTOR.as_bytes(),
        "copy the canonical signature vector here"
    );
}

/// Sends `body` to the webhook with `headers` from the address `ip`.
async fn post_from(app: &Application, ip: &str, body: &str, headers: &[(&'static str, String)]) -> TestResponse {
    let ip: std::net::IpAddr = ip.parse().expect("an address");
    let mut request = app.post(HOOK).with_ip(ip).header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(name, value);
    }
    request.body(body.to_string()).await
}

/// Strangers who call without a signature use up their own limit only: the message of the service itself, such as "paid",
/// still gets through.
#[laravel::test(app = create)]
async fn calls_without_a_signature_never_use_up_the_limit_of_the_service(app: Application) {
    assert_test_database().await;
    approved(greeting_service("GreetingCloud", "1.0.0")).await;
    let queue = queue::fake();
    let body = json!({ "capability": "greeting", "event": "solved", "data": {} }).to_string();
    for call in 0..130 {
        let refused = post_from(&app, "203.0.113.9", &body, &[]).await;
        assert!(
            [401, 429].contains(&refused.status().as_u16()),
            "{call}: {}",
            refused.status()
        );
    }
    let now = laravel::now().timestamp().as_second();
    let headers = signed(SECRET, &body, now, "55555555555555555555555555555555");
    post_from(&app, "198.51.100.7", &body, &headers).await.assert_accepted();
    queue.assert_pushed_times::<DispatchServiceWebhook>(1);
}

/// The messages of one service are still limited, whatever addresses they come from; a refused one may be sent again.
#[laravel::test(app = create)]
async fn the_signed_messages_of_a_service_are_limited_across_addresses(app: Application) {
    assert_test_database().await;
    approved(greeting_service("GreetingCloud", "1.0.0")).await;
    let queue = queue::fake();
    let body = json!({ "capability": "greeting", "event": "solved", "data": {} }).to_string();
    let now = laravel::now().timestamp().as_second();
    // WHY more than 120: the limit fills up again little by little, two a second.
    let mut accepted = 0;
    let refused = loop {
        assert!(accepted < 200, "never limited");
        let headers = signed(SECRET, &body, now, &format!("{accepted:032x}"));
        let ip = format!("198.51.100.{}", accepted % 3 + 1);
        let answer = post_from(&app, &ip, &body, &headers).await;
        if answer.status().as_u16() == 429 {
            break headers;
        }
        answer.assert_accepted();
        accepted += 1;
    };
    assert!(accepted >= 120, "{accepted}");
    queue.assert_pushed_times::<DispatchServiceWebhook>(accepted);
    laravel::task::sleep(Duration::from_millis(1200)).await;
    post_from(&app, "198.51.100.9", &body, &refused).await.assert_accepted();
}
