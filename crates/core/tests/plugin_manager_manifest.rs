//! Feature-Test: S-Cart Rust reads `gp247.json` exactly as the shared spec says, on the vector shared with the
//! S-Cart PHP docs (`tests/vectors/plugin-manager_manifest.json`, canonical copy in the PHP docs
//! `design-artifacts/test-vectors/`).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-manifest-contract
// @aidlc-adr ADR-plugin-manager-manifest-tier-sections
// @aidlc-adr ADR-compat-foundation-cross-platform-test-vectors

use std::fs;
use std::path::{Path, PathBuf};

use gp247_core::plugin_manager::domain::manifest::parse;
use serde_json::Value;

/// The vector shipped with the crate.
const VECTOR: &str = include_str!("vectors/plugin-manager_manifest.json");
/// Its file name, the same in the canonical folder.
const VECTOR_FILE: &str = "plugin-manager_manifest.json";

/// What reading the manifest of `case` gave, in the vector's terms.
fn outcome(case: &Value) -> Result<(), Vec<String>> {
    let manifest = case["input"]["manifest"].to_string();
    parse(manifest.as_bytes())
        .map(|_| ())
        .map_err(|problems| problems.iter().map(|p| p.code.as_str().to_string()).collect())
}

#[test]
fn every_manifest_of_the_shared_vector_is_accepted_or_refused_with_the_expected_code() {
    let document: Value = serde_json::from_str(VECTOR).expect("valid vector JSON");
    let cases = document["cases"].as_array().expect("cases");
    assert!(
        cases.len() >= 20,
        "the vector must cover the spec, found {} cases",
        cases.len()
    );
    let failures: Vec<String> = cases
        .iter()
        .filter(|case| case["input"]["platform"] == "rust")
        .filter_map(|case| {
            let name = case["name"].as_str().unwrap_or("?");
            let expected = &case["expected"];
            match (expected["result"].as_str(), outcome(case)) {
                (Some("ok"), Ok(())) => None,
                (Some("error"), Err(codes)) if codes.iter().any(|c| Some(c.as_str()) == expected["code"].as_str()) => {
                    None
                }
                (_, got) => Some(format!("{name}: expected {expected}, got {got:?}")),
            }
        })
        .collect();
    assert!(
        failures.is_empty(),
        "manifest vector mismatches:\n{}",
        failures.join("\n")
    );
}

/// The S-Cart PHP docs folder: `GP247_PHP_SPEC_DIR`, else an `s-cart/aidlc-docs` folder next to any ancestor of
/// this crate (the main checkout and its worktrees alike).
fn canonical_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("GP247_PHP_SPEC_DIR") {
        return Some(PathBuf::from(dir).join("design-artifacts/test-vectors"));
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|dir| dir.join("s-cart/aidlc-docs/design-artifacts/test-vectors"))
        .find(|dir| dir.is_dir())
}

#[test]
fn the_shipped_manifest_vector_matches_the_canonical_php_copy() {
    let Some(canonical) = canonical_dir() else {
        // WHY pass: a public clone has no PHP docs; the check runs wherever the canonical copy is present.
        eprintln!("canonical vectors not found — copy check not run");
        return;
    };
    let theirs = fs::read(canonical.join(VECTOR_FILE)).unwrap_or_default();
    assert!(
        !theirs.is_empty() && theirs == VECTOR.as_bytes(),
        "{VECTOR_FILE} differs from {}: copy the canonical file here, then port the change",
        canonical.display()
    );
}
