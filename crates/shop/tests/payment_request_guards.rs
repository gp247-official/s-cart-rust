//! Feature-Test: the Unit keeps its architecture — money rules stay pure (no database, cache, queue, HTTP or container
//! access in `domain/`), and only the movement seam ever writes a movement, so no path can skip its checks.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-movement-ledger
// @aidlc-adr ADR-payment-request-movement-seam
// @aidlc-adr ADR-payment-request-module-and-money

use std::fs;
use std::path::{Path, PathBuf};

/// Every `.rs` file under `dir`.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).expect("readable source dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
    files
}

/// Source of the Unit.
fn unit_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/payment_request")
}

#[test]
fn money_rules_do_no_input_or_output() {
    let forbidden = [
        "db::",
        "cache::",
        "queue",
        "laravel::resolve",
        "laravel::http",
        "laravel::mail",
        "laravel::event",
        "task::spawn",
        "Inject<",
    ];
    let mut offences = Vec::new();
    for file in rust_files(&unit_dir().join("domain")) {
        let text = fs::read_to_string(&file).expect("source");
        for word in forbidden {
            if text.contains(word) {
                offences.push(format!("{} uses {word}", file.display()));
            }
        }
    }
    assert!(
        offences.is_empty(),
        "domain code must stay pure:\n{}",
        offences.join("\n")
    );
}

#[test]
fn only_the_movement_seam_writes_movements() {
    let mut writers = Vec::new();
    for file in rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src")) {
        let text = fs::read_to_string(&file).expect("source");
        let writes = text.contains("INSERT INTO gp247_payment_movement")
            || text.contains("UPDATE gp247_payment_movement")
            || text.contains("DELETE FROM gp247_payment_movement")
            || (text.contains("table(MOVEMENTS)") && (text.contains(".insert(") || text.contains(".update(")));
        if writes {
            writers.push(
                file.strip_prefix(env!("CARGO_MANIFEST_DIR"))
                    .unwrap_or(&file)
                    .display()
                    .to_string(),
            );
        }
    }
    assert_eq!(writers.len(), 1, "movement writers: {writers:?}");
    assert!(
        writers[0]
            .replace('\\', "/")
            .ends_with("payment_request/application/ledger.rs")
    );
}
