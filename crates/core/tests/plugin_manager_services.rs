//! Feature-Test: a store owner registers an external service plugin (P2) with its URL and shared key, reviews
//! what it provides, approves it, and the core keeps watching its health: a failing service disappears from the
//! capability providers and comes back when it answers again.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-story US-PLG-003
// @aidlc-adr ADR-plugin-manager-service-registration-and-health
// @aidlc-adr ADR-plugin-manager-capability-registry

mod support;

use std::sync::atomic::Ordering;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::capabilities::CapabilityRegistry;
use gp247_core::plugin_manager::application::lifecycle_services::ServiceRegistration;
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::application::service_health::{HealthOutcome, check_service};
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use laravel::db::col;
use laravel::testing::prelude::*;
use serde_json::json;
use support::extension_packages::{log_of, refusal_codes, service};
use support::external_services::{
    BASE, FakeService, GreetingCapability, SECRET, create, fake, greeting_service, manifest,
};

/// Registration form of the fake service.
fn registration() -> ServiceRegistration {
    ServiceRegistration {
        base_url: BASE.to_string(),
        secret: SECRET.to_string(),
        allow_private_network: false,
    }
}

/// Ids of the greeting providers offered to the root store.
async fn greeting_providers() -> Vec<String> {
    let registry = laravel::resolve::<CapabilityRegistry<GreetingCapability>>()
        .await
        .expect("greeting registry");
    let snapshot = service().await.active().current().await;
    registry
        .providers_for(&StoreId::root(), &snapshot)
        .into_iter()
        .map(|p| p.id)
        .collect()
}

/// Registers and approves the greeting service `key`.
async fn registered(key: &str) {
    let lifecycle = service().await;
    let staged = lifecycle
        .register_service(&registration(), &Actor::cli())
        .await
        .expect("register");
    assert_eq!(staged.key, key);
    lifecycle
        .approve(ExtensionGroup::Plugins, key, &staged.hash, &Actor::cli())
        .await
        .expect("approve");
}

/// The owner registers a service, sees it waiting for approval, approves it, and its greeting capability is
/// offered to the store; the shared key is stored as an encrypted configuration secret.
#[laravel::test(app = create)]
async fn an_approved_service_offers_its_capability_to_the_store(_app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    let lifecycle = service().await;

    let staged = lifecycle
        .register_service(&registration(), &Actor::cli())
        .await
        .expect("register");
    assert!(!staged.active, "waits for approval");
    assert!(greeting_providers().await.is_empty(), "not offered before approval");

    lifecycle
        .approve(ExtensionGroup::Plugins, "GreetingCloud", &staged.hash, &Actor::cli())
        .await
        .expect("approve");
    assert_eq!(greeting_providers().await, ["svc:GreetingCloud"]);
    assert_eq!(svc.bad_signatures.load(Ordering::SeqCst), 0, "every request was signed");

    let stored: Vec<(String, i32)> = laravel::db::table("gp247_admin_config")
        .select(["value", "security"])
        .filter(col("key").eq("GreetingCloud_service_secret"))
        .get()
        .await
        .expect("secret row");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].1, 1, "a configuration secret");
    assert_ne!(stored[0].0, SECRET, "encrypted at rest");

    let actions: Vec<String> = log_of("GreetingCloud").await.into_iter().map(|(a, _, _)| a).collect();
    assert_eq!(actions, ["service_registered", "approved"]);
}

/// A service whose provider is offered answers through the signing client: the greeting reaches it.
#[laravel::test(app = create)]
async fn the_capability_of_a_service_is_answered_by_the_service(_app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let http = fake(&svc);
    registered("GreetingCloud").await;

    let registry = laravel::resolve::<CapabilityRegistry<GreetingCapability>>()
        .await
        .expect("greeting registry");
    let snapshot = service().await.active().current().await;
    let provider = registry.providers_for(&StoreId::root(), &snapshot).remove(0).provider;
    assert!(provider.greets("42").await);
    assert!(!provider.greets("41").await);
    http.assert_sent(|request| {
        request.url().ends_with("/greeting/check") && request.header("x-gp247-service") == Some("GreetingCloud")
    });
}

/// A service providing a capability this binary does not know, or a version outside N / N-1, is refused and
/// nothing is stored.
#[laravel::test(app = create)]
async fn a_service_with_unknown_capabilities_or_versions_is_refused(_app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(manifest(
        "Teleport",
        "1.0.0",
        json!([{ "name": "teleport", "version": 1 }, { "name": "greeting", "version": 3 }]),
        json!([]),
    ));
    let _http = fake(&svc);
    let result = service().await.register_service(&registration(), &Actor::cli()).await;
    assert_eq!(
        refusal_codes(&result),
        [
            ProblemCode::CapabilityUnknown,
            ProblemCode::CapabilityVersionUnsupported
        ]
    );
    let records = laravel::db::table("gp247_admin_extension")
        .count()
        .await
        .expect("count");
    assert_eq!(records, 0);
    let services = laravel::db::table("gp247_admin_extension_service")
        .count()
        .await
        .expect("count");
    assert_eq!(services, 0);
}

/// A captcha service is refused at registration: it could check an answer but never show its challenge on a form, so
/// no form could use it. Captchas of plugins compiled into the binary are not concerned.
#[laravel::test(app = create)]
async fn a_captcha_service_is_refused_because_no_form_could_show_it(_app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(manifest(
        "CaptchaCloud",
        "1.0.0",
        json!([{ "name": "captcha", "version": 1 }]),
        json!([]),
    ));
    let _http = fake(&svc);
    let result = service().await.register_service(&registration(), &Actor::cli()).await;
    assert_eq!(refusal_codes(&result), [ProblemCode::CapabilityUnknown]);
}

/// A short shared key, an address on the private network and a service that does not answer are refused.
#[laravel::test(app = create)]
async fn bad_keys_private_addresses_and_silent_services_are_refused(_app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    let lifecycle = service().await;
    let short = ServiceRegistration {
        secret: "short".into(),
        ..registration()
    };
    assert_eq!(
        refusal_codes(&lifecycle.register_service(&short, &Actor::cli()).await),
        [ProblemCode::ServiceSecretInvalid]
    );
    for url in [
        "https://127.0.0.1/gp247",
        "https://169.254.169.254/latest",
        "http://svc.example/gp247",
    ] {
        let private = ServiceRegistration {
            base_url: url.into(),
            ..registration()
        };
        assert_eq!(
            refusal_codes(&lifecycle.register_service(&private, &Actor::cli()).await),
            [ProblemCode::ServiceAddressBlocked],
            "{url}"
        );
    }
    svc.signs.store(false, Ordering::SeqCst);
    assert_eq!(
        refusal_codes(&lifecycle.register_service(&registration(), &Actor::cli()).await),
        [ProblemCode::ServiceBadResponse],
        "an unsigned answer is not trusted"
    );
}

/// Three failed health checks hide the service from the providers and the log records it; a healthy check
/// brings it back.
#[laravel::test(app = create)]
async fn a_failing_service_is_hidden_after_three_failures_and_comes_back(_app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    registered("GreetingCloud").await;
    assert_eq!(greeting_providers().await, ["svc:GreetingCloud"]);

    svc.failing.store(true, Ordering::SeqCst);
    for _ in 0..2 {
        assert!(matches!(
            check_service("GreetingCloud").await,
            HealthOutcome::Failing { .. }
        ));
        assert_eq!(
            greeting_providers().await,
            ["svc:GreetingCloud"],
            "still offered below the threshold"
        );
    }
    check_service("GreetingCloud").await;
    assert!(greeting_providers().await.is_empty(), "hidden at the threshold");

    svc.failing.store(false, Ordering::SeqCst);
    assert!(matches!(
        check_service("GreetingCloud").await,
        HealthOutcome::Healthy { .. }
    ));
    assert_eq!(greeting_providers().await, ["svc:GreetingCloud"], "offered again");
    let actions: Vec<String> = log_of("GreetingCloud").await.into_iter().map(|(a, _, _)| a).collect();
    assert!(
        actions.ends_with(&["service_down".to_string(), "service_up".to_string()]),
        "{actions:?}"
    );
}

/// A new manifest with the same capabilities runs at once; one adding a capability waits for approval and the
/// approved one keeps running.
#[laravel::test(app = create)]
async fn a_changed_manifest_needs_a_new_approval_only_when_its_capabilities_change(_app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    registered("GreetingCloud").await;
    let lifecycle = service().await;

    svc.serve(greeting_service("GreetingCloud", "1.1.0"));
    let same = lifecycle
        .refresh_service("GreetingCloud", &Actor::cli())
        .await
        .expect("refresh");
    assert!(same.active, "same capabilities: runs at once");

    svc.serve(manifest(
        "GreetingCloud",
        "2.0.0",
        json!([{ "name": "greeting", "version": 1, "features": ["invisible"] }]),
        json!(["service.webhook"]),
    ));
    let changed = lifecycle
        .refresh_service("GreetingCloud", &Actor::cli())
        .await
        .expect("refresh");
    assert!(!changed.active, "new capability features wait for approval");
    let snapshot = lifecycle.active().current().await;
    let running = snapshot
        .get(ExtensionGroup::Plugins, "GreetingCloud")
        .expect("still running");
    assert_eq!(running.version.as_str(), "1.1.0");
}

/// Turning a service off for the site hides it; removing it deletes its key and row but keeps the log.
#[laravel::test(app = create)]
async fn a_disabled_or_removed_service_is_no_longer_offered(_app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    registered("GreetingCloud").await;
    let lifecycle = service().await;

    lifecycle
        .set_enabled(ExtensionGroup::Plugins, "GreetingCloud", None, false, &Actor::cli())
        .await
        .expect("disable");
    assert!(greeting_providers().await.is_empty());

    lifecycle
        .uninstall(ExtensionGroup::Plugins, "GreetingCloud", &Actor::cli())
        .await
        .expect("remove");
    let secrets = laravel::db::table("gp247_admin_config")
        .filter(col("key").eq("GreetingCloud_service_secret"))
        .count()
        .await
        .expect("count");
    assert_eq!(secrets, 0);
    assert!(!log_of("GreetingCloud").await.is_empty(), "the log stays");
}

/// Rejecting a service never approved removes it; rejecting a new manifest of a running service keeps the
/// approved one; a store row of a global service is refused.
#[laravel::test(app = create)]
async fn a_pending_manifest_can_be_rejected(_app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    let lifecycle = service().await;
    lifecycle
        .register_service(&registration(), &Actor::cli())
        .await
        .expect("register");
    lifecycle
        .reject_pending(ExtensionGroup::Plugins, "GreetingCloud", &Actor::cli())
        .await
        .expect("reject");
    assert!(
        !lifecycle
            .is_service(ExtensionGroup::Plugins, "GreetingCloud")
            .await
            .expect("read")
    );

    registered("GreetingCloud").await;
    svc.serve(manifest(
        "GreetingCloud",
        "2.0.0",
        json!([{ "name": "greeting", "version": 1, "features": ["audio"] }]),
        json!([]),
    ));
    let changed = lifecycle
        .refresh_service("GreetingCloud", &Actor::cli())
        .await
        .expect("refresh");
    assert!(!changed.active);
    lifecycle
        .reject_pending(ExtensionGroup::Plugins, "GreetingCloud", &Actor::cli())
        .await
        .expect("reject the new manifest");
    let snapshot = lifecycle.active().current().await;
    assert_eq!(
        snapshot
            .get(ExtensionGroup::Plugins, "GreetingCloud")
            .map(|e| e.version.as_str().to_string()),
        Some("1.0.0".to_string())
    );
    let store = StoreId::root();
    let result = lifecycle
        .set_enabled(
            ExtensionGroup::Plugins,
            "GreetingCloud",
            Some(&store),
            false,
            &Actor::cli(),
        )
        .await;
    assert_eq!(refusal_codes(&result), [ProblemCode::ActionNotAllowed]);
}

/// A running service has no files on this site, so the doctor has nothing of it to compare: the integrity line passes.
// @aidlc-story US-plugin-manager-package-integrity
#[laravel::test(app = create)]
async fn a_running_service_passes_the_integrity_check_of_the_doctor(app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    registered("GreetingCloud").await;
    let result = app.command_args(vec!["gp247:doctor", "--json"]).await;
    let output = result.output().to_string();
    let line = output
        .lines()
        .find(|line| line.trim_start().starts_with('{'))
        .expect("JSON envelope");
    let envelope: serde_json::Value = serde_json::from_str(line).expect("JSON");
    let integrity = envelope["data"]["checks"]
        .as_array()
        .and_then(|checks| checks.iter().find(|row| row["name"] == "extension_integrity"))
        .cloned()
        .expect("the integrity line");
    assert_eq!(integrity["status"], "pass", "{integrity}");
}

/// `doctor` warns about a service hidden after failures and says which one.
#[laravel::test(app = create)]
async fn doctor_warns_about_a_hidden_service(app: Application) {
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    registered("GreetingCloud").await;
    svc.failing.store(true, Ordering::SeqCst);
    for _ in 0..3 {
        check_service("GreetingCloud").await;
    }
    let result = app.command_args(vec!["gp247:doctor", "--json"]).await;
    let output = result.output().to_string();
    assert!(output.contains("extension_services"), "{output}");
    assert!(
        output.contains("GreetingCloud: hidden after repeated failures"),
        "{output}"
    );
}
