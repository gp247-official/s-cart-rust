//! Feature-Test: the core shop rules give the same results as S-Cart PHP on the shared test vectors
//! (`tests/vectors/`, canonical copy in the S-Cart PHP docs `design-artifacts/test-vectors/`).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-domain-port-verified
// @aidlc-story US-CMP-002
// @aidlc-story US-CMP-tax-rate-precision
// @aidlc-story US-CMP-stock-zero-not-for-sale
// @aidlc-story US-CMP-prefixed-id-collision-safe
// @aidlc-story US-CMP-public-release-migration-contract
// @aidlc-adr ADR-compat-foundation-cross-platform-test-vectors
// @aidlc-adr ADR-compat-foundation-money-decimal-base-currency

use std::fs;
use std::path::{Path, PathBuf};

use gp247_core::kernel::{Currency, CurrencyCode, ExchangeRate, UlidIdGenerator, round_half_away};
use gp247_shop::compat_foundation::domain::discount_allocation::allocate_discount;
use gp247_shop::compat_foundation::domain::line_tax::line_tax;
use gp247_shop::compat_foundation::domain::order_totals::{OrderLine, TotalRow, compute_totals};
use gp247_shop::compat_foundation::domain::payment_status::{PaymentStatus, balance};
use gp247_shop::compat_foundation::domain::stock_policy::{ProductForSale, ProductKind, SaleSettings, is_for_sale};
use laravel::numeric::Decimal;
use serde_json::Value;

/// Vector files shipped with the crate; every one must match the canonical PHP copy.
const VECTOR_FILES: [&str; 7] = [
    "compat-foundation_currency-display.json",
    "compat-foundation_discount-allocation.json",
    "compat-foundation_line-tax.json",
    "compat-foundation_order-totals.json",
    "compat-foundation_payment-status.json",
    "compat-foundation_prefixed-id.json",
    "compat-foundation_sale-eligibility.json",
];

/// Parsed vector document.
fn vector(json: &str) -> Value {
    serde_json::from_str(json).expect("valid vector JSON")
}

/// Cases of a vector document; an empty list fails, since it would let the rule pass unchecked.
fn cases(doc: &Value) -> &[Value] {
    let cases = doc["cases"].as_array().expect("cases array");
    assert!(!cases.is_empty(), "vector {} has no cases", doc["rule"]);
    cases
}

/// Decimal from a vector string such as `"+66.67"`.
fn dec(value: &Value) -> Decimal {
    let text = value.as_str().expect("decimal string");
    text.trim_start_matches('+').parse().expect("decimal")
}

/// Money figure as stored (2 places), written like the vectors.
fn money(value: &Decimal) -> String {
    round_half_away(value, 2).to_string()
}

/// Asserts no case failed, listing every failing case by name.
fn assert_all_match(rule: &str, failures: Vec<String>) {
    assert!(
        failures.is_empty(),
        "{rule}: cases differ from PHP:\n{}",
        failures.join("\n")
    );
}

/// Runs `check` on every case and collects the names and details of those that differ.
fn check_cases(doc: &Value, check: impl Fn(&Value) -> Option<String>) -> Vec<String> {
    cases(doc)
        .iter()
        .filter_map(|case| check(case).map(|detail| format!("{}: {detail}", case["name"])))
        .collect()
}

#[test]
fn line_tax_matches_php_rounded_once_per_line() {
    let doc = vector(include_str!("vectors/compat-foundation_line-tax.json"));
    let failures = check_cases(&doc, |case| {
        let input = &case["input"];
        let got = money(&line_tax(
            &dec(&input["unit_price"]),
            &dec(&input["qty"]),
            &dec(&input["rate"]),
        ));
        let want = case["expected"]["tax"].as_str().unwrap();
        (got != want).then(|| format!("got {got}, PHP {want}"))
    });
    assert_all_match("line-tax", failures);
}

#[test]
fn an_order_discount_is_split_across_lines_like_php() {
    let doc = vector(include_str!("vectors/compat-foundation_discount-allocation.json"));
    let failures = check_cases(&doc, |case| {
        let input = &case["input"];
        let lines: Vec<Decimal> = input["line_totals"].as_array().unwrap().iter().map(dec).collect();
        let got: Vec<String> = allocate_discount(&lines, &dec(&input["discount"]))
            .iter()
            .map(money)
            .collect();
        let want: Vec<String> = case["expected"]["shares"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        (got != want).then(|| format!("got {got:?}, PHP {want:?}"))
    });
    assert_all_match("discount-allocation", failures);
}

#[test]
fn order_totals_sign_each_row_by_code_like_php() {
    let doc = vector(include_str!("vectors/compat-foundation_order-totals.json"));
    let failures = check_cases(&doc, |case| {
        let input = &case["input"];
        let lines: Vec<OrderLine> = input["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| OrderLine {
                subtotal: dec(&l["subtotal"]),
                tax_rate: dec(&l["rate"]),
            })
            .collect();
        let rows: Vec<TotalRow> = input["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| TotalRow {
                code: r["code"].as_str().unwrap().to_string(),
                value: dec(&r["value"]),
            })
            .collect();
        let totals = compute_totals(&lines, &rows);
        let got = [money(&totals.subtotal), money(&totals.tax), money(&totals.total)];
        let want = ["subtotal", "tax", "total"].map(|k| case["expected"][k].as_str().unwrap().to_string());
        (got != want).then(|| format!("got {got:?}, PHP {want:?}"))
    });
    assert_all_match("order-totals", failures);
}

#[test]
fn payment_status_follows_the_balance_like_php() {
    let doc = vector(include_str!("vectors/compat-foundation_payment-status.json"));
    let failures = check_cases(&doc, |case| {
        let input = &case["input"];
        let received: Decimal = input["movements"].as_array().unwrap().iter().map(dec).sum();
        let owed = balance(&dec(&input["total"]), &received);
        let got = (money(&owed), u64::from(PaymentStatus::derive(&received, &owed).id()));
        let want = (
            case["expected"]["balance"].as_str().unwrap().to_string(),
            case["expected"]["status"].as_u64().unwrap(),
        );
        (got != want).then(|| format!("got {got:?}, PHP {want:?}"))
    });
    assert_all_match("payment-status", failures);
}

#[test]
fn prices_display_in_each_currency_like_php() {
    let doc = vector(include_str!("vectors/compat-foundation_currency-display.json"));
    let failures = check_cases(&doc, |case| {
        let input = &case["input"];
        let c = &input["currency"];
        let currency = Currency {
            code: CurrencyCode::parse(c["code"].as_str().unwrap()).unwrap(),
            name: String::new(),
            symbol: c["symbol"].as_str().unwrap().to_string(),
            precision: u8::try_from(c["precision"].as_u64().unwrap()).unwrap(),
            symbol_first: c["symbol_first"].as_u64() == Some(1),
            thousands: c["thousands"].as_str().unwrap().to_string(),
            exchange_rate: ExchangeRate::new(dec(&input["rate"])).unwrap(),
            is_base: false,
        };
        let got = currency.display(&dec(&input["amount"]), input["space_between_symbol"].as_bool().unwrap());
        let want = case["expected"]["text"].as_str().unwrap();
        (got != want).then(|| format!("got {got:?}, PHP {want:?}"))
    });
    assert_all_match("currency-display", failures);
}

#[test]
fn a_product_is_for_sale_under_the_same_conditions_as_php() {
    let doc = vector(include_str!("vectors/compat-foundation_sale-eligibility.json"));
    let failures = check_cases(&doc, |case| {
        let input = &case["input"];
        let flag = |key: &str| input["config"][key].as_i64() == Some(1);
        let settings = SaleSettings {
            show_price: flag("product_price"),
            preorder: flag("product_preorder"),
            sell_out_of_stock: flag("product_buy_out_of_stock"),
            manage_stock: flag("product_stock"),
        };
        let p = &input["product"];
        let product = ProductForSale {
            active: p["status"].as_i64() == Some(1),
            stock: dec(&p["stock"]),
            kind: ProductKind::from_stored(i16::try_from(p["kind"].as_i64().unwrap()).unwrap()),
            available_from: p["date_available"].as_str().map(|t| t.parse().unwrap()),
        };
        let now = input["now"].as_str().unwrap().parse().unwrap();
        let got = is_for_sale(&settings, &product, now);
        let want = case["expected"]["for_sale"].as_bool().unwrap();
        (got != want).then(|| format!("got {got}, PHP {want}"))
    });
    assert_all_match("sale-eligibility", failures);
}

/// New ids follow the PHP shape; where PHP falls back to a plain UUID, Rust refuses (deviation Q-B1b-6).
#[test]
fn new_ids_carry_the_upper_case_prefix_like_php_and_bad_prefixes_are_refused() {
    let doc = vector(include_str!("vectors/compat-foundation_prefixed-id.json"));
    let failures = check_cases(&doc, |case| {
        let prefix = case["input"]["prefix"].as_str().unwrap();
        let expected = &case["expected"];
        let generated = UlidIdGenerator.next(prefix);
        match (expected["shape"].as_str().unwrap(), generated) {
            ("prefixed-ulid", Ok(id)) => {
                let want_len = usize::try_from(expected["length"].as_u64().unwrap()).unwrap();
                (id.prefix() != expected["prefix"].as_str().unwrap() || id.as_str().len() != want_len)
                    .then(|| format!("got {id}, PHP shape {expected}"))
            }
            ("plain-uuid", Err(_)) => None,
            (shape, got) => Some(format!("PHP {shape}, Rust {got:?}")),
        }
    });
    assert_all_match("prefixed-id", failures);
}

/// Folder of the canonical vectors: `GP247_PHP_SPEC_DIR` or the S-Cart PHP docs next to this repository.
fn canonical_dir() -> PathBuf {
    std::env::var_os("GP247_PHP_SPEC_DIR")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../s-cart/aidlc-docs"),
            PathBuf::from,
        )
        .join("design-artifacts/test-vectors")
}

/// A vector changed in the PHP docs fails the build until the copy here (and the port) follows.
#[test]
fn the_shipped_vectors_match_the_canonical_php_copy() {
    let canonical = canonical_dir();
    if !canonical.is_dir() {
        // WHY pass: a public clone has no PHP docs; the check runs wherever the canonical copy is present.
        eprintln!(
            "canonical vectors not found at {} — copy check not run",
            canonical.display()
        );
        return;
    }
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    let mut differences = Vec::new();
    for name in VECTOR_FILES {
        let theirs = fs::read(canonical.join(name)).unwrap_or_default();
        let ours = fs::read(local.join(name)).unwrap_or_default();
        if theirs.is_empty() || theirs != ours {
            differences.push(name.to_string());
        }
    }
    let unknown: Vec<String> = fs::read_dir(&canonical)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        // WHY the prefix: other units (plugin-manager) keep their own vectors in the same canonical folder.
        .filter(|n| n.starts_with("compat-foundation_") && n.ends_with(".json") && !VECTOR_FILES.contains(&n.as_str()))
        .collect();
    assert!(
        differences.is_empty() && unknown.is_empty(),
        "vectors out of sync with {}: changed {differences:?}, not ported yet {unknown:?}",
        canonical.display()
    );
}
