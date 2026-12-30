//! Every label the order screens and services use exists in the seeded English texts: a missing key would show as a raw
//! key on the screen, which neither TypeScript nor a request test notices.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-adr ADR-shop-admin-order-screen-composition

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Prefixes of translation keys.
const GROUPS: [&str; 7] = [
    "admin.",
    "action.",
    "order.",
    "cart.",
    "customer.",
    "validation.",
    "product.",
];
/// Texts shaped like a key that are not labels: payment purposes and total row titles built at run time.
const NOT_LABELS: [&str; 3] = ["order.balance", "order.checkout", "order.refund"];

/// Labels whose text has a placeholder, each given its value where it is used.
const FILLED: [&str; 7] = [
    // `application/order/ledger.rs`: the order.
    "admin.notice.payment_on_ended_order",
    "admin.notice.payment_over_order",
    "admin.order.payment_request_other_currency",
    "admin.order.payment_request_desc_balance",
    "admin.order.payment_request_desc_refund",
    "admin.order.payment_request_over",
    "cart.item_over_qty",
];

/// Whether `text` has a `:placeholder`.
fn has_placeholder(text: &str) -> bool {
    text.split(':')
        .skip(1)
        .any(|rest| rest.starts_with(|c: char| c.is_ascii_lowercase()))
}

/// Files of `dir` (not recursive) ending in one of `ends`.
fn files(dir: &Path, ends: &[&str]) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            ends.iter().any(|end| name.ends_with(end)) && !name.contains(".test.")
        })
        .collect()
}

/// Quoted texts of `source` shaped like a translation key.
fn keys(source: &str) -> BTreeSet<String> {
    source
        .split(['"', '\'', '`'])
        .filter(|text| {
            GROUPS.iter().any(|group| text.starts_with(group))
                && !text.ends_with('.')
                && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
        })
        .filter(|text| !NOT_LABELS.contains(text))
        .map(str::to_string)
        .collect()
}

#[test]
fn every_label_of_the_order_screens_is_translated() {
    let shop = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut used = BTreeSet::new();
    for (dir, ends) in [
        ("resources/js/order", &[".ts", ".tsx"][..]),
        ("resources/js/pages/order", &[".tsx"][..]),
        ("src/shop_admin/application/order", &[".rs"][..]),
        ("src/shop_admin/domain/order", &[".rs"][..]),
    ] {
        for file in files(&shop.join(dir), ends) {
            used.extend(keys(&std::fs::read_to_string(&file).unwrap()));
        }
    }
    for file in files(&shop.join("src/shop_admin/infrastructure/handlers"), &[".rs"]) {
        if file.file_name().unwrap().to_string_lossy().starts_with("order") {
            used.extend(keys(&std::fs::read_to_string(&file).unwrap()));
        }
    }
    // Keys built at run time.
    for field in [
        "first_name",
        "last_name",
        "email",
        "phone",
        "company",
        "city",
        "district",
        "ward",
        "address1",
        "address2",
        "address3",
        "country",
        "postcode",
        "note",
        "payment_method",
        "shipping_method",
        "shipping",
        "discount",
        "received",
    ] {
        used.insert(format!("order.{field}"));
    }
    for row in [
        "subtotal",
        "tax",
        "shipping",
        "discount",
        "other_fee",
        "total",
        "received",
        "balance",
    ] {
        used.insert(format!("order.totals.{row}"));
    }
    for list in ["order_status", "payment_status", "shipping_status"] {
        used.insert(format!("admin.menu_titles.{list}"));
    }

    let mut seeded = BTreeMap::new();
    for dir in [shop.join("resources/seed"), shop.join("../core/resources/seed")] {
        for file in files(&dir, &["languages.json"]) {
            let rows: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            for row in rows.as_array().into_iter().flatten() {
                // Rows are `[key, text, position, locale]`, or the same as an object in one file.
                let (key, text, locale) = match row {
                    serde_json::Value::Array(row) => (row[0].as_str(), row[1].as_str(), row[3].as_str()),
                    row => (row["code"].as_str(), row["text"].as_str(), row["location"].as_str()),
                };
                if let (Some(key), Some(text), Some("en")) = (key, text, locale) {
                    seeded.insert(key.to_string(), text.to_string());
                }
            }
        }
    }
    let missing: Vec<&String> = used.iter().filter(|key| !seeded.contains_key(*key)).collect();
    let unfilled: Vec<&String> = used
        .iter()
        .filter(|key| seeded.get(*key).is_some_and(|text| has_placeholder(text)) && !FILLED.contains(&key.as_str()))
        .collect();
    assert!(used.len() > 60, "the scan found too few labels: {}", used.len());
    assert!(missing.is_empty(), "labels without a text: {missing:#?}");
    assert!(
        unfilled.is_empty(),
        "labels with a placeholder nobody fills: {unfilled:#?}"
    );
}
