//! Feature-Test: every `gp247:*` command speaks the same contract — with `--json` it prints exactly one JSON
//! envelope on stdout with a stable error code, refuses to run on a database that is down or not installed,
//! and never leaks internal details; the one binary lists the framework's server and worker commands too.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-005
// @aidlc-story US-CLI-004
// @aidlc-story US-system-cli-single-binary-subcommands
// @aidlc-adr ADR-system-cli-command-output-envelope
// @aidlc-adr ADR-system-cli-runtime-precondition-guard
// @aidlc-adr ADR-system-cli-command-naming

mod support;

use std::path::{Path, PathBuf};

use gp247_core::CoreServiceProvider;
use gp247_core::admin_shell::infrastructure::commands::{PASSWORD_AGAIN_PROMPT, PASSWORD_PROMPT};
use gp247_core::testing::{TEST_ENV, assert_test_database};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::Value;

const UNREACHABLE_DATABASE: &str = "postgres://scart_test:unused@127.0.0.1:1/scart_test_unreachable";
const INTERNAL_ERROR_MESSAGE: &str = "The command failed unexpectedly; the details are in the application log.";

/// The core on a database that cannot be reached.
fn database_down() -> Application {
    Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
        })
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("DATABASE_URL", UNREACHABLE_DATABASE)
        .with_envs(TEST_ENV)
        .create()
}

/// The one JSON envelope a `--json` run printed, with the fields every envelope carries.
fn envelope(output: &str, command: &str) -> Value {
    let lines: Vec<&str> = output.lines().filter(|line| !line.trim().is_empty()).collect();
    assert_eq!(
        lines.len(),
        1,
        "expected exactly one JSON line on stdout, got: {output}"
    );
    let envelope: Value =
        serde_json::from_str(lines[0]).unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {output}"));
    assert_eq!(envelope["command"], command, "{envelope}");
    assert!(envelope["ok"].is_boolean() && envelope["data"].is_object() && envelope["warnings"].is_array());
    if envelope["ok"] == false {
        assert!(envelope["error"]["code"].is_string() && envelope["error"]["message"].is_string());
    } else {
        assert_eq!(envelope["error"], Value::Null);
    }
    envelope
}

/// A command needing the database answers `database_unreachable` when it is down, and names no secret.
#[laravel::test(app = database_down)]
async fn commands_refuse_to_run_on_a_database_that_is_down(app: Application) {
    for (command, args) in [
        ("gp247:seed-languages", vec!["gp247:seed-languages", "--json"]),
        (
            "gp247:admin-password",
            vec!["gp247:admin-password", "owner", "--force", "--json"],
        ),
        ("gp247:schema-report", vec!["gp247:schema-report", "--json"]),
    ] {
        let result = app.command_args(args).await;
        result.assert_exit_code(1);
        let envelope = envelope(result.output(), command);
        assert_eq!(envelope["error"]["code"], "database_unreachable", "{command}");
        assert!(!result.output().contains("unused@"), "{command}");
    }
}

/// An unexpected failure is reported as `internal_error` with a fixed message; table and column names stay
/// in the log.
#[laravel::test(app = support::create)]
async fn an_unexpected_failure_is_reported_without_internal_details(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    db::query!("ALTER TABLE gp247_admin_user RENAME COLUMN username TO username_renamed")
        .statement()
        .await
        .expect("rename column inside the test transaction");

    let result = app
        .command_args(["gp247:admin-password", "owner", "--force", "--json"])
        .await;
    result.assert_exit_code(1);
    let envelope = envelope(result.output(), "gp247:admin-password");
    assert_eq!(envelope["error"]["code"], "internal_error");
    assert_eq!(envelope["error"]["message"], INTERNAL_ERROR_MESSAGE);
    assert!(!result.output().contains("username"), "{}", result.output());
}

/// The secret key and the language seed report their result as data a script can read.
#[laravel::test(app = support::create)]
async fn existing_commands_report_their_result_as_json(app: Application) {
    assert_test_database().await;

    let key = app.command_args(["gp247:secret-key", "--json"]).await;
    key.assert_successful();
    let key = envelope(key.output(), "gp247:secret-key");
    assert!(
        key["data"]["key"].as_str().is_some_and(|k| k.starts_with("base64:")),
        "{key}"
    );

    let seed = app.command_args(["gp247:seed-languages", "--json"]).await;
    seed.assert_successful();
    let seed = envelope(seed.output(), "gp247:seed-languages");
    assert!(
        seed["data"]["languages"].is_u64() && seed["data"]["translations"].is_u64(),
        "{seed}"
    );

    let rotate = app.command_args(["gp247:secret-rotate", "--json"]).await;
    rotate.assert_exit_code(1);
    assert_eq!(
        envelope(rotate.output(), "gp247:secret-rotate")["error"]["code"],
        "keys_missing"
    );
}

/// Creating an administrator from a script: success data, field errors, and a missing password.
#[laravel::test(app = support::create)]
async fn creating_an_administrator_reports_fields_and_codes_as_json(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let create = [
        "gp247:admin-create",
        "--username",
        "owner",
        "--email",
        "owner@example.test",
        "--json",
    ];

    let created = app
        .command_args(create)
        .expects_password(PASSWORD_PROMPT, "Correct-Horse-9")
        .await;
    created.assert_successful();
    let created = envelope(created.output(), "gp247:admin-create");
    assert_eq!(created["data"]["username"], "owner");
    assert!(created["data"]["id"].as_str().is_some_and(|id| id.starts_with("AU")));

    let taken = app
        .command_args(create)
        .expects_password(PASSWORD_PROMPT, "Correct-Horse-9")
        .await;
    taken.assert_exit_code(1);
    let taken = envelope(taken.output(), "gp247:admin-create");
    assert_eq!(taken["error"]["code"], "invalid_input");
    assert!(taken["data"]["errors"]["username"].is_array(), "{taken}");

    let typed = [
        "gp247:admin-create",
        "--username",
        "third",
        "--email",
        "third@example.test",
    ];
    let mismatch = app
        .command_args(typed.iter().copied().chain(["--password-stdin", "--json"]))
        .expects_password(PASSWORD_PROMPT, "Correct-Horse-9")
        .expects_password(PASSWORD_AGAIN_PROMPT, "Correct-Horse-8")
        .await;
    mismatch.assert_exit_code(1);
    let mismatch = envelope(mismatch.output(), "gp247:admin-create");
    assert_eq!(mismatch["error"]["code"], "invalid_input");
    assert!(mismatch["data"]["errors"]["password"].is_array(), "{mismatch}");

    let other = [
        "gp247:admin-create",
        "--username",
        "second",
        "--email",
        "second@example.test",
        "--json",
    ];
    let missing = app.command_args(other).await;
    missing.assert_exit_code(1);
    assert_eq!(
        envelope(missing.output(), "gp247:admin-create")["error"]["code"],
        "password_required"
    );
}

/// One binary: `list` shows the framework's server, worker and scheduler commands next to the GP247 ones.
#[laravel::test(app = support::create)]
async fn one_binary_lists_server_worker_and_gp247_commands(app: Application) {
    app.command("list")
        .await
        .assert_successful()
        .assert_output_contains("serve")
        .assert_output_contains("queue:work")
        .assert_output_contains("schedule:work")
        .assert_output_contains("gp247:doctor")
        .assert_output_contains("gp247:info")
        .assert_output_contains("gp247:admin-password");
}

/// Workspace root (two levels above this crate).
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every `.rs` file under `dir`.
fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

/// Every `gp247:*` command in the workspace takes the shared `OutputFormat` (`--json`), so a new command
/// cannot ship without the contract.
#[test]
fn every_gp247_command_takes_the_shared_json_flag() {
    let root = workspace_root();
    let mut files = Vec::new();
    for dir in ["crates", "src", "extensions"] {
        rust_files(&root.join(dir), &mut files);
    }
    let mut commands = 0;
    let mut missing = Vec::new();
    for file in files
        .iter()
        .filter(|f| !f.components().any(|c| c.as_os_str() == "tests"))
    {
        let source = std::fs::read_to_string(file).unwrap_or_default();
        for (start, _) in source.match_indices("#[command(\"gp247:") {
            commands += 1;
            let rest = &source[start..];
            let signature = rest.find(") -> ").map_or(rest, |end| &rest[..end]);
            if !signature.contains("format: OutputFormat") {
                let name = rest.lines().next().unwrap_or_default().to_string();
                missing.push(format!("{}: {name}", file.display()));
            }
        }
    }
    assert!(
        commands >= 9,
        "expected the GP247 commands to be found, found {commands}"
    );
    assert!(
        missing.is_empty(),
        "commands without `#[command(flatten)] format: OutputFormat`: {missing:#?}"
    );
}
