//! Feature-Test: a permission grants exactly the requests S-Cart PHP grants, on the shared test vector
//! `tests/vectors/rbac_http-uri.json` (proposed for the canonical PHP docs `design-artifacts/test-vectors/`).
// @aidlc-unit rbac
// @aidlc-story US-RBAC-001
// @aidlc-story US-rbac-handler-authorization
// @aidlc-adr ADR-rbac-single-authorization-decision
// @aidlc-adr ADR-compat-foundation-cross-platform-test-vectors

use gp247_core::rbac::domain::http_uri::{AccessMethod, HttpUri};
use serde_json::Value;

/// The vector document, shipped with the crate.
const VECTOR: &str = include_str!("vectors/rbac_http-uri.json");

/// A string field of a case input, failing loudly when missing.
fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input[key]
        .as_str()
        .unwrap_or_else(|| panic!("case input `{key}` must be a string"))
}

/// Every case of the vector gives the expected grant.
#[test]
fn a_permission_grants_exactly_what_s_cart_php_grants() {
    let document: Value = serde_json::from_str(VECTOR).expect("valid vector JSON");
    let cases = document["cases"].as_array().expect("cases");
    assert!(!cases.is_empty(), "an empty vector would let the rule pass unchecked");
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let input = &case["input"];
            let (uri, _) = HttpUri::parse_lenient(text(input, "http_uri"));
            let granted = uri.matches(
                AccessMethod::of(text(input, "method")),
                text(input, "path"),
                input["template"].as_str(),
            );
            let expected = case["expected"]["granted"].as_bool().expect("expected.granted");
            (granted != expected).then(|| format!("{}: got {granted}, expected {expected}", case["name"]))
        })
        .collect();
    assert!(failures.is_empty(), "vector cases failed:\n{}", failures.join("\n"));
}
