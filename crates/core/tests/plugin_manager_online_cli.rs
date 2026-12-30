//! Feature-Test: the marketplace from the command line. An operator connects the site, searches, installs and
//! updates from a script with `--json`; no license is ever printed.
// @aidlc-unit plugin-manager
// @aidlc-story US-CLI-002
// @aidlc-story US-CLI-register-license
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

mod support;

use gp247_core::testing::assert_test_database;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::extension_packages::Package;
use support::online_market::{Offer, connected, install_and_approve, main_key, market, running, unconnected};

/// Test application not connected yet.
fn fresh() -> Application {
    unconnected().create()
}

/// Test application on an address of this machine.
fn on_localhost() -> Application {
    unconnected().with_env("APP_URL", "http://localhost").create()
}

/// Runs `args` with `--json` and returns the one envelope printed, asserting the exit code.
async fn run(app: &Application, args: &[&str], exit: u8) -> Value {
    let mut all = args.to_vec();
    all.push("--json");
    let result = app.command_args(all).await;
    result.assert_exit_code(exit);
    let line = result
        .output()
        .lines()
        .find(|line| line.trim_start().starts_with('{'))
        .unwrap_or_else(|| panic!("no JSON envelope in: {}", result.output()));
    let envelope: Value = serde_json::from_str(line).expect("JSON");
    assert_eq!(envelope["command"], args[0], "{envelope}");
    envelope
}

/// Plugin `key` at `version`.
fn plugin(key: &str, version: &str) -> Offer {
    Offer::of(Package::plugin(key, version), main_key())
}

/// The site is connected, searched and served from a script; the license it got is not printed.
#[laravel::test(app = fresh)]
async fn a_site_is_connected_and_served_from_a_script(app: Application) {
    assert_test_database().await;
    let _http = market(vec![plugin("Banner", "1.0"), plugin("Other", "2.0")]);
    let refused = run(&app, &["gp247:ext-install", "--key", "Banner", "--type", "plugin"], 1).await;
    assert_eq!(refused["error"]["code"], "marketplace_not_connected");
    assert!(
        refused["error"]["message"]
            .as_str()
            .expect("message")
            .contains("gp247:ext-register-license")
    );

    let connected = run(&app, &["gp247:ext-register-license"], 0).await;
    assert_eq!(connected["data"]["site"], "https://shop.example.com");
    assert!(!connected.to_string().contains("GPLA"), "{connected}");

    let found = run(&app, &["gp247:ext-search", "plugin", "--keyword", "ban"], 0).await;
    let rows = found["data"]["items"].as_array().expect("items");
    assert_eq!(
        (rows.len(), &rows[0]["key"], &rows[0]["state"]),
        (1, &json!("Banner"), &json!("install"))
    );

    let staged = run(&app, &["gp247:ext-install", "--key", "Banner", "--type", "plugin"], 0).await;
    assert_eq!(
        (&staged["data"]["key"], &staged["data"]["status"]),
        (&json!("Banner"), &json!("pending_approval"))
    );
    let again = run(&app, &["gp247:ext-install", "--key", "Banner", "--type", "plugin"], 0).await;
    assert_eq!(again["data"]["status"], "pending_approval");
}

/// A site registered under an address of this machine is warned: the connection does not hold for the real shop.
#[laravel::test(app = on_localhost)]
async fn registering_a_local_address_warns(app: Application) {
    assert_test_database().await;
    let _http = market(Vec::new());
    let connected = run(&app, &["gp247:ext-register-license"], 0).await;
    assert_eq!(connected["data"]["local_site"], true);
    let shown = app.command_args(vec!["gp247:ext-register-license"]).await;
    assert!(shown.output().contains("APP_URL"), "{}", shown.output());
}

/// One extension, or every one, is updated; nothing newer is a success; a failure of one does not stop the rest
/// and shows in the exit code.
#[laravel::test(app = connected)]
async fn extensions_are_updated_one_by_one_or_all_at_once(app: Application) {
    assert_test_database().await;
    {
        let _http = market(vec![
            plugin("Banner", "1.0"),
            plugin("Other", "1.0"),
            plugin("Third", "1.0"),
        ]);
        for key in ["Banner", "Other", "Third"] {
            install_and_approve(key).await;
        }
        let same = run(&app, &["gp247:ext-update", "plugin", "Banner"], 0).await;
        assert_eq!(same["data"]["up_to_date"], json!(["Banner"]));
    }
    let broken = plugin("Other", "1.1").serving(b"broken".to_vec(), false);
    let _http = market(vec![plugin("Banner", "1.1"), broken]);
    let all = run(&app, &["gp247:ext-update", "--all"], 1).await;
    let data = &all["data"];
    assert_eq!(
        data["updated"],
        json!([{ "key": "Banner", "status": "activated", "version": "1.1" }])
    );
    assert_eq!(data["up_to_date"], json!(["Third"]));
    assert_eq!(data["failed"][0]["key"], "Other");
    assert_eq!(data["failed"][0]["code"], "checksum_mismatch");
    assert_eq!(running("Banner").await.as_deref(), Some("1.1"));
    assert_eq!(running("Other").await.as_deref(), Some("1.0"));

    let missing = run(&app, &["gp247:ext-update", "plugin", "Nope"], 1).await;
    assert_eq!(missing["error"]["code"], "not_installed");
    let unclear = run(&app, &["gp247:ext-update"], 1).await;
    assert_eq!(unclear["error"]["code"], "invalid_input");
}

/// A marketplace that does not answer is an error of its own, never "nothing found" or "up to date".
#[laravel::test(app = connected)]
async fn a_silent_marketplace_is_reported_as_such(app: Application) {
    assert_test_database().await;
    {
        let _http = market(vec![plugin("Banner", "1.0")]);
        install_and_approve("Banner").await;
    }
    let _http = client::fake().with("market.example/*", client::failed_connection());
    for args in [
        vec!["gp247:ext-search", "plugin"],
        vec!["gp247:ext-update", "plugin", "Banner"],
        vec!["gp247:ext-install", "--key", "Other", "--type", "plugin"],
    ] {
        assert_eq!(run(&app, &args, 1).await["error"]["code"], "marketplace_unreachable");
    }
}

/// A package comes either from a path or from the marketplace, never from both or neither.
#[laravel::test(app = connected)]
async fn a_package_has_one_source(app: Application) {
    assert_test_database().await;
    let http = market(Vec::new());
    for args in [
        vec!["gp247:ext-install"],
        vec![
            "gp247:ext-install",
            "./package.zip",
            "--key",
            "Banner",
            "--type",
            "plugin",
        ],
        vec!["gp247:ext-install", "--key", "Banner"],
        vec!["gp247:ext-install", "--key", "Banner", "--type", "widget"],
        vec!["gp247:ext-search", "widget"],
    ] {
        assert_eq!(run(&app, &args, 1).await["error"]["code"], "invalid_input");
    }
    http.assert_nothing_sent();
}
