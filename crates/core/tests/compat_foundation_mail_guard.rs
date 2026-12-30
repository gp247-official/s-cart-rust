//! Feature-Test (static guard): every mail of GP247 goes through `outbound::to`, which picks the store's SMTP account;
//! no source file sends straight through the framework's mail facade. Needs no database and no framework boot.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-mail-delivery-hardening
// @aidlc-adr ADR-compat-foundation-mail-store-routing

use std::fs;
use std::path::{Path, PathBuf};

/// Calls that would send without choosing the store's mailer.
const DIRECT_SENDS: [&str; 5] = [
    "mail::to(",
    "mail::send(",
    "mail::queue(",
    "mail::send_background(",
    "mail::mailer(",
];
/// Sending functions of the facade that an import could bring in under a bare name.
const SENDING_NAMES: [&str; 5] = ["to", "send", "queue", "send_background", "mailer"];
/// The one file allowed to call them, from the workspace root.
const ROUTER: &str = "crates/core/src/compat_foundation/application/outbound.rs";

/// Workspace root (two levels above this crate's manifest).
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// Rust files under `dir`, skipping build output.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !matches!(entry.file_name().to_str(), Some("target" | "node_modules" | ".git")) {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

/// Source files of every crate, extension and the app (tests excluded: they may use the mail fake directly).
fn sources() -> Vec<PathBuf> {
    let root = workspace_root();
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    for parent in ["crates", "extensions"] {
        let Ok(members) = fs::read_dir(root.join(parent)) else {
            continue;
        };
        for member in members.flatten() {
            rust_files(&member.path().join("src"), &mut files);
        }
    }
    files
}

/// Lines of `text` calling the mail facade directly or importing its sending functions, ignoring comments.
fn direct_sends(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .filter(|line| DIRECT_SENDS.iter().any(|call| calls(line, call)) || imports_a_send(line))
        .map(|line| line.trim().to_string())
        .collect()
}

/// Whether `line` imports a sending function of `laravel::mail` (`use laravel::mail::to;`, `use laravel::mail::{to, …}`),
/// which would let a later bare `to(…)` bypass the router.
fn imports_a_send(line: &str) -> bool {
    let line = line.trim();
    let Some(imported) = line
        .strip_prefix("use laravel::mail::")
        .or_else(|| line.strip_prefix("pub use laravel::mail::"))
    else {
        return false;
    };
    imported
        .trim_end_matches(';')
        .trim_start_matches('{')
        .trim_end_matches('}')
        .split(',')
        .filter_map(|name| name.split_whitespace().next())
        .any(|name| SENDING_NAMES.contains(&name))
}

/// Whether `line` calls `call` on the `mail` module itself, not on a module whose name ends in `mail`
/// (`order_mail::send` is the shop's own function).
fn calls(line: &str, call: &str) -> bool {
    line.match_indices(call)
        .any(|(at, _)| !line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// No mail leaves GP247 without going through the step that picks the store's SMTP account.
#[test]
fn no_mail_is_sent_straight_through_the_framework_bypassing_the_choice_of_smtp() {
    let mut found = Vec::new();
    let router = workspace_root().join(ROUTER);
    for file in sources() {
        if file == router {
            continue;
        }
        let text = fs::read_to_string(&file).expect("read source");
        for line in direct_sends(&text) {
            found.push(format!("{}: {line}", file.display()));
        }
    }
    assert!(
        found.is_empty(),
        "send mail through outbound::to:\n{}",
        found.join("\n")
    );
}

/// The guard recognises a direct send and ignores a comment.
#[test]
fn the_guard_catches_a_direct_send() {
    assert_eq!(direct_sends("    mail::to(&user).send(letter).await?;").len(), 1);
    assert_eq!(direct_sends("    laravel::mail::queue(letter).await?;").len(), 1);
    assert!(direct_sends("    // mail::to(&user) is forbidden").is_empty());
    assert!(direct_sends("    order_mail::send(&order, Audience::Customer).await").is_empty());
    assert!(direct_sends("    outbound::to(&store, &user).await?.send(letter).await?;").is_empty());
    assert_eq!(direct_sends("use laravel::mail::to;").len(), 1);
    assert_eq!(direct_sends("use laravel::mail::{Mailable, send as deliver};").len(), 1);
    assert!(direct_sends("use laravel::mail::{Address, Mailable, Message};").is_empty());
    assert!(direct_sends("use laravel::mail::{self, PendingMail};").is_empty());
}
