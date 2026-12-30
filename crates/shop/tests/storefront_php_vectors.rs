//! Feature-Test: the storefront's search terms, document weights and prices match S-Cart PHP case by case (vectors
//! generated from the PHP code, `tests/vectors/SOURCE.storefront.md`).
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-story US-storefront-currency-display-precision
// @aidlc-adr ADR-storefront-product-search-index
// @aidlc-adr ADR-storefront-effective-price-and-cart-line

use gp247_shop::storefront::domain::effective_price::{ProductPrice, Promotion};
use gp247_shop::storefront::domain::search::document::{LanguageText, SearchDocument};
use gp247_shop::storefront::domain::search::tokenizer;
use laravel::numeric::Decimal;
use laravel::time::civil::DateTime;
use serde_json::Value;

/// Reads a vector file of this crate.
fn vectors(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/vectors")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(&path).expect("vector file")).expect("vector json")
}

fn cases<'a>(file: &'a Value, section: &str) -> &'a Vec<Value> {
    file[section].as_array().unwrap_or_else(|| panic!("section {section}"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("array")
        .iter()
        .map(|item| item.as_str().expect("string").to_string())
        .collect()
}

/// Every text normalises, splits and turns into index and keyword terms exactly as in S-Cart PHP.
#[test]
fn search_terms_match_php_for_every_vector() {
    let file = vectors("storefront_search-tokenizer.json");
    let mut failures = Vec::new();
    for case in cases(&file, "normalize") {
        let input = case["input"].as_str().expect("input");
        let got = tokenizer::normalize(input);
        if got != case["expected"].as_str().expect("expected") {
            failures.push(format!("normalize {input:?} -> {got:?}"));
        }
    }
    for (section, run) in [
        (
            "words",
            (|text: &str| tokenizer::words(&tokenizer::normalize(text))) as fn(&str) -> Vec<String>,
        ),
        ("terms", tokenizer::terms),
        ("query_terms", tokenizer::query_terms),
    ] {
        for case in cases(&file, section) {
            let input = case["input"].as_str().expect("input");
            let got = run(input);
            if got != strings(&case["expected"]) {
                failures.push(format!("{section} {input:?} -> {got:?}"));
            }
        }
    }
    for case in cases(&file, "compact") {
        let input = case["input"].as_str().expect("input");
        if tokenizer::compact(input) != case["expected"].as_str().expect("expected") {
            failures.push(format!("compact {input:?}"));
        }
    }
    for case in cases(&file, "query") {
        let input = case["input"].as_str().expect("input");
        let keyword = tokenizer::keyword(input);
        let terms = tokenizer::query_terms(&keyword);
        if keyword != case["expected"]["keyword"].as_str().expect("keyword")
            || terms != strings(&case["expected"]["terms"])
        {
            failures.push(format!("query {input:?} -> {keyword:?} {terms:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} mismatches:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Every product gives the same terms and weights per language as S-Cart PHP indexes.
#[test]
fn document_postings_match_php_for_every_vector() {
    let file = vectors("storefront_search-document.json");
    let mut failures = Vec::new();
    for case in cases(&file, "cases") {
        let product = &case["product"];
        let text = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_string();
        let texts = product["descriptions"]
            .as_object()
            .map(|languages| {
                languages
                    .iter()
                    .map(|(lang, fields)| LanguageText {
                        lang: lang.clone(),
                        name: text(fields, "name"),
                        keyword: text(fields, "keyword"),
                        description: text(fields, "description"),
                        categories: fields["categories"]
                            .as_array()
                            .map(|_| strings(&fields["categories"]))
                            .unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let document = SearchDocument {
            sku: text(product, "sku"),
            alias: text(product, "alias"),
            brand: text(product, "brand_name"),
            texts,
        };
        let got: Value = document
            .postings()
            .into_iter()
            .map(|(lang, postings)| {
                let map: serde_json::Map<String, Value> = postings
                    .into_iter()
                    .map(|(term, weight)| (term, Value::from(weight)))
                    .collect();
                (lang, Value::Object(map))
            })
            .collect::<serde_json::Map<_, _>>()
            .into();
        let expected = &case["expected"];
        let same_order = |value: &Value| -> Vec<(String, Vec<String>)> {
            value
                .as_object()
                .map(|map| {
                    map.iter()
                        .map(|(lang, terms)| {
                            (
                                lang.clone(),
                                terms
                                    .as_object()
                                    .map(|t| t.keys().cloned().collect())
                                    .unwrap_or_default(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        if got != *expected || same_order(&got) != same_order(expected) {
            failures.push(format!("{}: got {got}", case["name"]));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Prices, promotion windows, old price and percent off match S-Cart PHP; the two float quirks of PHP 8.3
/// `round()` are the known exceptions (exact decimals here — `percent_off`).
#[test]
fn prices_match_php_for_every_vector() {
    let file = vectors("storefront_effective-price.json");
    let decimal = |value: &Value| value.as_str().expect("decimal").parse::<Decimal>().expect("decimal");
    let time = |value: &Value| value.as_str().map(|text| text.parse::<DateTime>().expect("time"));
    let mut failures = Vec::new();
    for case in cases(&file, "cases") {
        let name = case["name"].as_str().unwrap_or_default();
        let promotion = case["promotion"].as_object().map(|promotion| Promotion {
            price: decimal(&promotion["price_promotion"]),
            status: i32::try_from(promotion["status_promotion"].as_i64().unwrap_or(0)).unwrap_or(0),
            starts: time(&promotion["date_start"]),
            ends: time(&promotion["date_end"]),
        });
        let now = time(&case["now"]).expect("now");
        let price = ProductPrice::at(decimal(&case["price"]), promotion.as_ref(), now);
        let adds: Vec<Decimal> = case["add_prices"]
            .as_array()
            .expect("adds")
            .iter()
            .map(decimal)
            .collect();
        let expected = &case["expected"];
        let old = expected["price_old"]
            .as_str()
            .map(|text| text.parse::<Decimal>().expect("old"));
        let percent = expected["percent_discount"].as_i64();
        let quirk = name.contains("PHP quirk");
        let ok = price.final_price == decimal(&expected["retail"])
            && price.promotion_running == expected["promotion_active"].as_bool().unwrap_or_default()
            && price.unit_price(&adds) == decimal(&expected["unit_price"])
            && price.old_price() == old
            && (quirk || price.percent_off() == percent);
        if !ok {
            failures.push(format!(
                "{name}: {price:?} unit {} percent {:?}",
                price.unit_price(&adds),
                price.percent_off()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
