//! Feature-Test: `docs/api/openapi.json` says what the API does, no more and no less. An application is written from that
//! file, so a route, a field or an include missing on either side is a mistake.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-reference-docs
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-CMP-api-public-field-allowlist
// @aidlc-story US-api-sync-changed-since-filter
// @aidlc-story US-api-sync-event-read
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use gp247_core::api_sync::application::events::known_types;
use gp247_core::compat_foundation::application::api::resource::{Kind, Resource, Source, View};
use gp247_front::api::{BANNER, PAGE};
use gp247_shop::compat_foundation::application::api::resources::{
    BRAND, CATEGORY, CUSTOMER, CUSTOMER_ADDRESS, HISTORY, ORDER, ORDER_LINE, ORDER_TOTAL, PRODUCT, SUPPLIER,
    TRANSACTION,
};
use laravel::testing::prelude::*;
use serde_json::{Map, Value};

/// Each kind of record and its schema.
const SCHEMAS: [(&Resource, &str); 13] = [
    (&PRODUCT, "Product"),
    (&CATEGORY, "Category"),
    (&BRAND, "Brand"),
    (&SUPPLIER, "Supplier"),
    (&CUSTOMER, "Customer"),
    (&CUSTOMER_ADDRESS, "CustomerAddress"),
    (&ORDER, "Order"),
    (&ORDER_LINE, "OrderLine"),
    (&ORDER_TOTAL, "OrderTotal"),
    (&TRANSACTION, "OrderTransaction"),
    (&HISTORY, "OrderHistory"),
    (&BANNER, "Banner"),
    (&PAGE, "Page"),
];
const VISITOR: View = View {
    admin: false,
    detail: true,
};
const STAFF: View = View {
    admin: true,
    detail: true,
};
/// Told by S-Cart PHP in words only: the shop's custom fields, which it takes under the same name.
const IN_WORDS: [(&str, &str); 2] = [("Register", "fields"), ("Profile", "fields")];
const METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

/// The JSON file at `path`.
fn json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).expect("JSON")
}

/// The description of this version of the API.
fn description() -> Value {
    json(&Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/api/openapi.json"))
}

/// `GET /api/v2/…` of every operation of `document`.
fn operations(document: &Value) -> BTreeMap<String, Value> {
    let mut found = BTreeMap::new();
    for (path, methods) in document["paths"].as_object().expect("paths") {
        for (method, operation) in methods.as_object().expect("methods") {
            if METHODS.contains(&method.as_str()) {
                found.insert(format!("{} {path}", method.to_uppercase()), operation.clone());
            }
        }
    }
    found
}

/// The properties of schema `name`.
fn properties<'d>(document: &'d Value, name: &str) -> &'d Map<String, Value> {
    document["components"]["schemas"][name]["properties"]
        .as_object()
        .unwrap_or_else(|| panic!("no schema {name}"))
}

/// Every route is described, and everything described is served.
#[laravel::test]
async fn the_description_has_every_route_and_no_other(app: Application) {
    let served: BTreeSet<String> = app
        .routes()
        .iter()
        .filter(|route| route.uri.starts_with("/api/v2/"))
        .flat_map(|route| {
            route
                .methods
                .iter()
                .filter(|method| **method != "HEAD")
                .map(|method| format!("{method} {}", route.uri))
                .collect::<Vec<_>>()
        })
        .collect();
    let described: BTreeSet<String> = operations(&description()).into_keys().collect();
    assert_eq!(served, described);
}

/// Every field is described with who sees it and when.
#[test]
fn the_description_has_every_field_and_no_other() {
    let document = description();
    let flag = |property: &Value, name: &str| property[name] == true;
    for (resource, schema) in SCHEMAS {
        let described = properties(&document, schema);
        let told: BTreeSet<&str> = resource.shown(STAFF).map(|field| field.name).collect();
        let includes: BTreeSet<&str> = resource.offered(STAFF).map(|include| include.name).collect();
        let all: BTreeSet<&str> = told.union(&includes).copied().collect();
        let named: BTreeSet<&str> = described.keys().map(String::as_str).collect();
        assert_eq!(all, named, "{schema}");
        for field in resource.shown(STAFF) {
            let property = &described[field.name];
            let list = View { detail: false, ..STAFF };
            assert_eq!(
                flag(property, "x-gp247-admin-only"),
                !field.shows(VISITOR),
                "{schema}.{}",
                field.name
            );
            assert_eq!(
                flag(property, "x-gp247-detail-only"),
                !field.shows(list),
                "{schema}.{}",
                field.name
            );
        }
        for include in resource.offered(STAFF).filter(|include| !told.contains(include.name)) {
            assert!(
                flag(&described[include.name], "x-gp247-include"),
                "{schema}.{}",
                include.name
            );
        }
    }
}

/// Every moment is told one way, and described so.
#[test]
fn the_description_tells_how_moments_are_written() {
    let document = description();
    for (resource, schema) in SCHEMAS {
        for field in resource.shown(STAFF) {
            if matches!(field.source, Source::Column(_, Kind::Time)) {
                let told = &properties(&document, schema)[field.name];
                let text = told["description"].as_str().unwrap_or_default();
                assert!(
                    text.contains("ISO 8601") && !text.contains("not ISO"),
                    "{schema}.{}: {text}",
                    field.name
                );
                assert!(
                    told["example"]
                        .as_str()
                        .is_none_or(|example| example.ends_with("+00:00"))
                );
            }
        }
    }
}

/// The names a list can be filtered and sorted by are told in the description of its route.
#[test]
fn the_description_names_every_filter_order_and_include() {
    let operations = operations(&description());
    for (resource, _) in SCHEMAS {
        for (group, admin) in [("front", false), ("core", true)] {
            let Some(operation) = operations.get(&format!("GET /api/v2/{group}/{}/list", resource.kind)) else {
                continue;
            };
            let view = View { admin, detail: false };
            let text = operation["description"].as_str().expect("a description");
            let names = resource
                .filters_of(view)
                .map(|filter| filter.name)
                .chain(resource.sorts.iter().copied())
                .chain(resource.offered(view).map(|include| include.name));
            for name in names {
                assert!(text.contains(name), "{group} {} does not tell {name}", resource.kind);
            }
        }
    }
}

/// Every list of the administrators can be read by the time of change, no list of the shop's visitors can, and both are told.
#[test]
fn the_description_tells_which_lists_follow_changes() {
    for (name, operation) in operations(&description()) {
        let Some(path) = name.strip_prefix("GET /api/v2/").filter(|path| path.ends_with("/list")) else {
            continue;
        };
        let parameters = operation["parameters"].as_array().expect("parameters");
        let told = |wanted: &str| parameters.iter().any(|parameter| parameter["name"] == wanted);
        let follows = path.starts_with("core/");
        assert_eq!(
            (told("updated_since"), told("page[after]")),
            (follows, follows),
            "{name}"
        );
    }
}

/// Every kind of event and everything it says is told.
#[laravel::test]
async fn the_description_names_every_event(_app: Application) {
    let document = description();
    let told = |name: &str| properties(&document, "Event")[name]["description"].to_string();
    let (kinds, says) = (told("type"), told("data"));
    let known = known_types();
    assert!(known.iter().count() >= 8);
    for kind in known.iter() {
        assert!(kinds.contains(kind.name), "{}", kind.name);
        let about = says
            .split_once(&format!("{}: ", kind.name))
            .unwrap_or_else(|| panic!("{}", kind.name))
            .1;
        let about = about.split_once(". ").map_or(about, |(about, _)| about);
        for field in kind.fields {
            assert!(about.contains(field), "{}: {field}", kind.name);
        }
    }
}

/// An application written for S-Cart PHP finds here what it finds there: every operation, field and error code of this
/// version is one of its own.
#[test]
#[ignore = "needs GP247_PHP_DOCS (the PHP aidlc-docs directory)"]
fn everything_here_is_there_in_s_cart_php() {
    let docs = std::env::var("GP247_PHP_DOCS").expect("GP247_PHP_DOCS names the PHP aidlc-docs directory");
    let theirs = json(&Path::new(&docs).join("../gp247-docs/api/openapi.json"));
    let ours = description();
    let their_operations = operations(&theirs);
    for (name, operation) in operations(&ours) {
        let same = their_operations
            .get(&name)
            .unwrap_or_else(|| panic!("{name} is not in S-Cart PHP"));
        for status in operation["responses"].as_object().expect("responses").keys() {
            assert!(same["responses"].get(status).is_some(), "{name} answers {status}");
        }
    }
    for (name, schema) in ours["components"]["schemas"].as_object().expect("schemas") {
        for property in schema["properties"].as_object().into_iter().flat_map(Map::keys) {
            let known = properties(&theirs, name).contains_key(property);
            assert!(known || IN_WORDS.contains(&(name, property)), "{name}.{property}");
        }
    }
    let codes = |document: &Value| -> BTreeSet<String> {
        let codes = &document["components"]["schemas"]["Error"]["properties"]["code"]["enum"];
        serde_json::from_value(codes.clone()).expect("codes")
    };
    assert!(codes(&ours).is_subset(&codes(&theirs)));
}
