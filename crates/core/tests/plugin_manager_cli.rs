//! Feature-Test: a publisher creates a key and signs a package from the command line; an operator trusts the
//! key, installs, approves, switches and removes the package from a script with `--json`, and destructive
//! steps — and only those — need `--force`.
// @aidlc-unit plugin-manager
// @aidlc-story US-CLI-002
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events

mod support;

use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::scratch_dir;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::extension_packages::Package;

/// The one JSON envelope a `--json` run printed.
fn envelope(output: &str, command: &str) -> Value {
    let line = output
        .lines()
        .find(|line| line.trim_start().starts_with('{'))
        .unwrap_or_else(|| panic!("no JSON envelope in: {output}"));
    let envelope: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("not JSON ({e}): {output}"));
    assert_eq!(envelope["command"], command, "{envelope}");
    envelope
}

/// Runs `args` and returns the envelope, asserting the exit code.
async fn run(app: &Application, args: &[&str], exit: u8) -> Value {
    let result = app.command_args(args.to_vec()).await;
    result.assert_exit_code(exit);
    envelope(result.output(), args[0])
}

/// The whole publisher-to-operator path from the command line, every step answering one JSON envelope.
#[laravel::test(app = support::extension_packages::create)]
async fn a_package_signed_with_a_new_key_is_installed_and_managed_from_a_script(app: Application) {
    assert_test_database().await;
    let keys = scratch_dir("gp247-cli-keys");
    let keys_dir = keys.to_string_lossy().into_owned();
    let made = run(&app, &["gp247:ext-keygen", &keys_dir, "--name", "acme", "--json"], 0).await;
    let public = made["data"]["public"].as_str().expect("public key file").to_string();
    let secret = made["data"]["secret"].as_str().expect("secret key file").to_string();
    assert!(
        !made.to_string().contains("PRIVATE"),
        "the secret key itself was printed"
    );

    let package = Package::plugin("Banner", "1.0").build();
    let package_dir = package.to_string_lossy().into_owned();
    let signed = run(&app, &["gp247:ext-sign", &package_dir, "--key", &secret, "--json"], 0).await;
    assert_eq!(signed["data"]["key_id"], made["data"]["key_id"]);

    let refused = run(&app, &["gp247:ext-install", &package_dir, "--json"], 1).await;
    assert_eq!(refused["error"]["code"], "signature_untrusted");

    run(
        &app,
        &["gp247:ext-key-add", &public, "--label", "Acme", "--force", "--json"],
        0,
    )
    .await;
    let listed = run(&app, &["gp247:ext-key-list", "--json"], 0).await;
    let labels: Vec<&str> = listed["data"]["keys"]
        .as_array()
        .expect("keys")
        .iter()
        .filter_map(|key| key["label"].as_str())
        .collect();
    assert_eq!(labels, ["marketplace-main", "marketplace-backup", "Acme"]);

    let staged = run(&app, &["gp247:ext-install", &package_dir, "--json"], 0).await;
    assert_eq!(staged["data"]["status"], "pending_approval");
    let approved = run(&app, &["gp247:ext-approve", "plugin", "Banner", "--force", "--json"], 0).await;
    assert_eq!(approved["data"]["version"], "1.0");

    run(&app, &["gp247:ext-disable", "plugin", "Banner", "--json"], 0).await;
    run(&app, &["gp247:ext-enable", "plugin", "Banner", "--json"], 0).await;
    let list = run(&app, &["gp247:ext-list", "--type", "plugin", "--json"], 0).await;
    let banner = list["data"]["extensions"]
        .as_array()
        .and_then(|all| all.iter().find(|e| e["key"] == "Banner"))
        .cloned()
        .expect("Banner listed");
    assert_eq!(
        (banner["active_version"].as_str(), banner["enabled"].as_bool()),
        (Some("1.0"), Some(true))
    );

    run(
        &app,
        &["gp247:ext-uninstall", "plugin", "Banner", "--force", "--json"],
        0,
    )
    .await;
    let list = run(&app, &["gp247:ext-list", "--json"], 0).await;
    assert!(!list.to_string().contains("\"Banner\""), "{list}");
}

/// Destructive steps from a script must say `--force` and without it nothing changes; switching an extension
/// on or off is not destructive and needs no confirmation.
#[laravel::test(app = support::extension_packages::create)]
async fn only_destructive_steps_from_a_script_need_force(app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    for args in [
        vec!["gp247:ext-uninstall", "plugin", "Banner", "--json"],
        vec!["gp247:ext-forget", "plugin", "Banner", "--json"],
        vec!["gp247:ext-purge", "--staging", "--json"],
    ] {
        let result = app.command_args(args.clone()).await;
        assert_ne!(result.exit_code(), 0, "{args:?} ran without --force");
    }
    let list = run(&app, &["gp247:ext-list", "--json"], 0).await;
    assert!(list.to_string().contains("\"Banner\""), "{list}");
    run(&app, &["gp247:ext-disable", "plugin", "Banner", "--json"], 0).await;
    run(&app, &["gp247:ext-enable", "plugin", "Banner", "--json"], 0).await;
}

/// Unknown types and stores are reported as input errors on the field at fault; a malformed key is refused.
#[laravel::test(app = support::extension_packages::create)]
async fn wrong_arguments_are_reported_on_their_field(app: Application) {
    assert_test_database().await;
    let bad_type = run(&app, &["gp247:ext-enable", "widget", "Banner", "--json"], 1).await;
    assert!(bad_type["data"]["errors"]["type"].is_array(), "{bad_type}");
    let bad_store = run(
        &app,
        &["gp247:ext-enable", "plugin", "Banner", "--store", "nowhere", "--json"],
        1,
    )
    .await;
    assert!(bad_store["data"]["errors"]["store"].is_array(), "{bad_store}");
    let bad_key = run(
        &app,
        &["gp247:ext-key-add", "not-a-key", "--label", "x", "--force", "--json"],
        1,
    )
    .await;
    assert_eq!(bad_key["error"]["code"], "signature_invalid", "{bad_key}");
}

/// Services are checked, refreshed and removed from a script on the `--json` contract; removing needs `--force`.
// @aidlc-story US-plugin-manager-external-service-registration
#[laravel::test(app = support::external_services::create)]
async fn services_are_managed_from_a_script(app: Application) {
    use gp247_core::plugin_manager::application::lifecycle_services::ServiceRegistration;
    use gp247_core::plugin_manager::application::records::Actor;
    use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
    use support::external_services::{BASE, FakeService, SECRET, fake, greeting_service};
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    let lifecycle = support::extension_packages::service().await;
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
    run(
        &app,
        &["gp247:ext-approve", "plugin", "GreetingCloud", "--force", "--json"],
        0,
    )
    .await;
    assert_eq!(staged.key, "GreetingCloud");
    let checked = run(&app, &["gp247:ext-service-check", "GreetingCloud", "--json"], 0).await;
    assert_eq!(checked["data"]["healthy"], true);
    run(&app, &["gp247:ext-service-refresh", "GreetingCloud", "--json"], 0).await;
    let unsafe_removal = app
        .command_args(vec!["gp247:ext-uninstall", "plugin", "GreetingCloud", "--json"])
        .await;
    assert_ne!(unsafe_removal.exit_code(), 0, "removal needs --force");
    run(
        &app,
        &["gp247:ext-uninstall", "plugin", "GreetingCloud", "--force", "--json"],
        0,
    )
    .await;
    assert!(
        !lifecycle
            .is_service(ExtensionGroup::Plugins, "GreetingCloud")
            .await
            .expect("read")
    );
    let unknown = app
        .command_args(vec!["gp247:ext-service-check", "Nobody", "--json"])
        .await;
    assert!(unknown.output().contains("not_found"), "{}", unknown.output());
}

/// Before approving, the operator reads everything the extension asks for: what a service provides is named next to its
/// permissions, as on the administration screen; nothing runs without the answer.
// @aidlc-story US-plugin-manager-external-service-registration
#[laravel::test(app = support::external_services::create)]
async fn approving_a_service_names_what_it_provides(app: Application) {
    use gp247_core::plugin_manager::application::lifecycle_services::ServiceRegistration;
    use gp247_core::plugin_manager::application::records::Actor;
    use support::external_services::{BASE, FakeService, SECRET, fake, greeting_service};
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    let registration = ServiceRegistration {
        base_url: BASE.into(),
        secret: SECRET.into(),
        allow_private_network: false,
    };
    support::extension_packages::service()
        .await
        .register_service(&registration, &Actor::cli())
        .await
        .expect("register");
    let asked = app
        .command_args(vec!["gp247:ext-approve", "plugin", "GreetingCloud"])
        .await;
    assert_ne!(asked.exit_code(), 0, "without a terminal nothing is approved");
    let text = format!("{}{}", asked.output(), asked.error_output());
    assert!(text.contains("greeting@1"), "{text}");
    assert!(text.contains("service.webhook"), "{text}");
}

/// Service and marketplace commands refuse missing keys and unknown services on their field, and the update
/// check reports an unreachable marketplace, all on the `--json` contract.
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-story US-PLG-005
#[laravel::test(app = support::external_services::create)]
async fn service_commands_refuse_bad_input_on_the_json_contract(app: Application) {
    use support::external_services::{BASE, FakeService, fake, greeting_service};
    assert_test_database().await;
    let svc = FakeService::new(greeting_service("GreetingCloud", "1.0.0"));
    let _http = fake(&svc);
    // WHY no key: tests read no terminal and no GP247_SERVICE_SECRET, so the key is empty and refused.
    let added = app.command_args(vec!["gp247:ext-service-add", BASE, "--json"]).await;
    assert!(added.output().contains("service_secret_invalid"), "{}", added.output());
    let private = app
        .command_args(vec![
            "gp247:ext-service-add",
            "http://10.0.0.5/gp247",
            "--allow-private-network",
            "--json",
        ])
        .await;
    assert!(
        private.output().contains("confirmation_required") || private.output().contains("\"ok\":false"),
        "{}",
        private.output()
    );
    let secret = app
        .command_args(vec!["gp247:ext-service-secret", "Nobody", "--force", "--json"])
        .await;
    assert!(secret.output().contains("not_found"), "{}", secret.output());
    let refresh = app
        .command_args(vec!["gp247:ext-service-refresh", "Nobody", "--json"])
        .await;
    assert!(refresh.output().contains("not_found"), "{}", refresh.output());
    let license = app
        .command_args(vec!["gp247:ext-license", "widget", "Paid", "--json"])
        .await;
    assert!(license.output().contains("invalid_input"), "{}", license.output());
    let updates = app.command_args(vec!["gp247:ext-check-update", "--json"]).await;
    assert!(
        updates.output().contains("marketplace_not_connected"),
        "the site is not connected: {}",
        updates.output()
    );
}
