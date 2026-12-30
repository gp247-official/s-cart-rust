//! Feature-Test: the doctor reports the state of extensions an operator must act on — orphans, versions whose
//! files changed, leftovers of interrupted operations, a storage it cannot write — and `gp247:info` lists the
//! running extensions.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-active-requires-source
// @aidlc-story US-PLG-orphan-source-missing-notice
// @aidlc-story US-CLI-extension-asset-repair
// @aidlc-story US-CLI-002
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer

mod support;

use std::fs;

use gp247_core::testing::assert_test_database;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::extension_packages::{Package, service};

/// The JSON envelope of a `--json` run.
fn envelope(output: &str) -> Value {
    let line = output
        .lines()
        .find(|l| l.trim_start().starts_with('{'))
        .expect("JSON envelope");
    serde_json::from_str(line).expect("JSON")
}

/// The doctor line named `name`.
fn check<'a>(envelope: &'a Value, name: &str) -> &'a Value {
    envelope["data"]["checks"]
        .as_array()
        .and_then(|checks| checks.iter().find(|row| row["name"] == name))
        .unwrap_or_else(|| panic!("no doctor line {name}: {envelope}"))
}

/// With every extension intact, the extension lines pass; `gp247:info` lists the running version.
#[laravel::test(app = support::extension_packages::create)]
async fn healthy_extensions_pass_the_doctor_and_are_listed_by_info(app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    let doctor = envelope(app.command_args(["gp247:doctor", "--json"]).await.output());
    for name in ["extension_storage_writable", "extension_integrity", "extension_orphans"] {
        assert_eq!(
            check(&doctor, name)["status"],
            "pass",
            "{name}: {}",
            check(&doctor, name)
        );
    }
    let info = envelope(app.command_args(["gp247:info", "--json"]).await.output());
    assert_eq!(info["data"]["extensions"], serde_json::json!(["Plugins/Banner@1.0"]));
}

/// An extension whose files vanished is reported as an orphan with its key, and the integrity line warns
/// (registered checks never block the site; only environment checks fail).
#[laravel::test(app = support::extension_packages::create)]
async fn an_extension_whose_files_vanished_is_reported_by_the_doctor(app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    fs::remove_dir_all(service().await.config().plugin_dir().join("Banner")).expect("remove files");
    let doctor = envelope(app.command_args(["gp247:doctor", "--json"]).await.output());
    let orphans = check(&doctor, "extension_orphans");
    assert_eq!(orphans["status"], "warn", "{orphans}");
    assert!(orphans.to_string().contains("Banner"), "{orphans}");
    assert!(
        orphans.to_string().contains("gp247:ext-forget plugin Banner"),
        "{orphans}"
    );
    assert!(
        !orphans.to_string().contains("reinstall"),
        "reinstalling an orphan is refused: {orphans}"
    );
    let integrity = check(&doctor, "extension_integrity");
    assert_eq!(integrity["status"], "warn", "{integrity}");
    assert!(integrity.to_string().contains("Banner"), "{integrity}");
}

/// Purging the staging directory removes only leftovers of interrupted operations (older than an hour); the
/// folder of an operation still running is left alone.
#[laravel::test(app = support::extension_packages::create)]
async fn purging_staging_leaves_an_operation_still_running_alone(app: Application) {
    assert_test_database().await;
    let staging = service().await.config().staging_dir();
    fs::create_dir_all(staging.join("interrupted")).expect("staging folder");
    let purged = envelope(
        app.command_args(["gp247:ext-purge", "--staging", "--force", "--json"])
            .await
            .output(),
    );
    assert_eq!(purged["ok"], true, "{purged}");
    assert_eq!(purged["data"]["removed"], 0, "{purged}");
    assert!(staging.join("interrupted").exists());
    assert_eq!(
        check(
            &envelope(app.command_args(["gp247:doctor", "--json"]).await.output()),
            "extension_staging_leftover"
        )["status"],
        "pass"
    );
}

/// A running extension whose file was edited on the server after installation is reported: the doctor hashes
/// the files again.
#[laravel::test(app = support::extension_packages::create)]
async fn a_running_extension_whose_file_was_edited_is_reported_by_the_doctor(app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").install().await;
    let block = service()
        .await
        .config()
        .plugin_dir()
        .join("Banner")
        .join("1.0")
        .join("views/blocks/banner_banner.html");
    assert!(block.is_file(), "{}", block.display());
    fs::write(&block, "<div>edited on the server</div>").expect("edit the block");
    let doctor = envelope(app.command_args(["gp247:doctor", "--json"]).await.output());
    let integrity = check(&doctor, "extension_integrity");
    assert_eq!(integrity["status"], "warn", "{integrity}");
    assert!(integrity.to_string().contains("Plugins/Banner"), "{integrity}");
}
