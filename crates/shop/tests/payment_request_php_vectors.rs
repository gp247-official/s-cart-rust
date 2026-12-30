//! Feature-Test: payment request money rules give the same results as S-Cart PHP on the shared vectors
//! (`tests/vectors/payment-request_money.json`, canonical copy in the S-Cart PHP docs `design-artifacts/test-vectors/`).
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-movement-ledger
// @aidlc-story US-payment-request-confirmed-money
// @aidlc-story US-payment-request-gateway-refund
// @aidlc-story US-payment-request-public-pay-page
// @aidlc-adr ADR-compat-foundation-cross-platform-test-vectors
// @aidlc-adr ADR-payment-request-movement-seam

use std::fs;
use std::path::{Path, PathBuf};

use gp247_shop::payment_request::domain::currency::{CurrencyCatalog, round_amount};
use gp247_shop::payment_request::domain::link::serving_store;
use gp247_shop::payment_request::domain::model::{
    Direction, MovementType, PaymentMovement, PaymentRequest, RequestStatus,
};
use gp247_shop::payment_request::domain::movement::{MovementDraft, PurposeState, derive_status, plan_movement};
use gp247_shop::payment_request::domain::refund::refundable;
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use serde_json::Value;

/// The vector file of this Unit.
const FILE: &str = "payment-request_money.json";

/// Decimal of a vector string.
fn dec(value: &Value) -> Decimal {
    value.as_str().expect("decimal string").parse().expect("decimal")
}

/// The catalog the generator configured.
fn catalog() -> CurrencyCatalog {
    CurrencyCatalog::new([("VND", 0), ("USD", 2), ("JPY", 0)])
}

/// A request in the state a movement case describes.
fn request(input: &Value, now: Timestamp) -> PaymentRequest {
    let accepts = input["accepts_money"].as_bool().unwrap_or(true);
    PaymentRequest {
        id: 1,
        direction: Direction::In,
        amount: dec(&input["request_amount"]),
        currency: input["currency"].as_str().unwrap_or("USD").to_string(),
        settled_amount: dec(&input["settled"]),
        status: if dec(&input["settled"]) > Decimal::from(0) {
            RequestStatus::PartiallySettled
        } else {
            RequestStatus::Open
        },
        purpose: "p".into(),
        subject_type: None,
        subject_id: None,
        store_id: "1".into(),
        gateway: None,
        gateway_ref: None,
        // WHY: "not taking money" is reproduced with a due time already past.
        expires_at: (!accepts).then(|| Timestamp::from_second(now.as_second() - 60).unwrap()),
        cancelled_at: None,
    }
}

/// What the Rust port answers for one case, written like the vector's `expected`.
fn answer(case: &Value) -> Value {
    let input = &case["input"];
    match case["kind"].as_str().unwrap_or_default() {
        "round" => {
            let code = input["currency"].as_str().unwrap_or_default();
            let precision = catalog().precision(code);
            serde_json::json!({
                "amount": round_amount(&dec(&input["amount"]), precision).normalized().to_string(),
                "precision": precision,
            })
        }
        "status" => {
            let status = derive_status(
                input["cancelled"].as_bool().unwrap_or(false),
                &dec(&input["settled"]),
                &dec(&input["amount"]),
            );
            serde_json::json!({ "status": status.as_str() })
        }
        "movement" => movement_answer(input),
        "refundable" => {
            let original = movement(1, MovementType::Collect, dec(&input["collected"]), None);
            let mut all = vec![original.clone()];
            for (i, refund) in input["refunds"].as_array().into_iter().flatten().enumerate() {
                all.push(movement(
                    i64::try_from(i).unwrap() + 2,
                    MovementType::Refund,
                    dec(refund),
                    Some(1),
                ));
            }
            serde_json::json!({ "left": refundable(&original, &all).normalized().to_string() })
        }
        "serving_store" => serde_json::json!({
            "serving": serving_store(input["store_id"].as_str().unwrap_or_default(), "1", input["has_domain"].as_bool()),
        }),
        other => panic!("unknown vector kind {other}"),
    }
}

/// A movement of request 1.
fn movement(id: i64, kind: MovementType, amount: Decimal, refund_of: Option<i64>) -> PaymentMovement {
    PaymentMovement {
        id,
        request_id: 1,
        kind,
        amount,
        gateway: "PayService".into(),
        gateway_ref: Some(format!("r{id}")),
        refund_of,
        paid_at: None,
        admin_id: None,
    }
}

/// The plan of a movement case.
fn movement_answer(input: &Value) -> Value {
    let now = Timestamp::from_second(1_800_000_000).unwrap();
    let req = request(input, now);
    let kind = if input["type"] == "refund" {
        MovementType::Refund
    } else {
        MovementType::Collect
    };
    let draft = MovementDraft {
        kind,
        amount: round_amount(&dec(&input["amount"]), catalog().precision(&req.currency)),
        gateway: "PayService".into(),
        confirmed: input["confirmed"].as_bool().unwrap_or(false),
    };
    let purpose = PurposeState {
        settleable: input["settleable"].as_bool().unwrap_or(true),
        allow_over: input["allow_over"].as_bool().unwrap_or(false),
    };
    match plan_movement(&req, &draft, purpose, now) {
        Ok(plan) => serde_json::json!({
            "refused": null,
            "settled_after": plan.settled_after.normalized().to_string(),
            "reconciled": plan.reconcile.is_some(),
            "notify_owner": plan.notify_owner,
        }),
        Err(rule) => serde_json::json!({ "refused": rule.code() }),
    }
}

/// Every case of the vector matches the Rust port.
#[test]
fn payment_request_money_rules_match_s_cart_php() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors").join(FILE);
    let doc: Value = serde_json::from_str(&fs::read_to_string(path).expect("vector file")).expect("vector JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 30, "the vector lost cases");
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let got = answer(case);
            (got != case["expected"]).then(|| format!("{}: expected {} got {}", case["name"], case["expected"], got))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} case(s) differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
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
fn the_shipped_payment_vector_matches_the_canonical_php_copy() {
    let canonical = canonical_dir().join(FILE);
    if !canonical.is_file() {
        // WHY pass: a public clone has no PHP docs; the check runs wherever the canonical copy is present.
        eprintln!(
            "canonical vector not found at {} — copy check not run",
            canonical.display()
        );
        return;
    }
    let ours = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors").join(FILE)).unwrap();
    assert_eq!(
        fs::read(&canonical).unwrap(),
        ours,
        "{FILE} differs from {}",
        canonical.display()
    );
}
