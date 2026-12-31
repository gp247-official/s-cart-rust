//! Calls to the administrators' API and what their answers hold.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract

// WHY: every test file that shares this module uses its own part of it.
#![allow(dead_code)]

use gp247_core::compat_foundation::application::api::switches::{CORE, turn};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// Password of the accounts [`super::staff`] makes.
pub const PASSWORD: &str = "Correct-Horse-9";

/// Path of a route of the administrators' API.
pub fn core(path: &str) -> String {
    format!("/api/v2/core{path}")
}

/// Opens the administrators' API, which a new site keeps shut.
pub async fn open_admin_api() {
    assert!(turn(CORE, true).await.expect("save the switch"));
}

/// Signs `username` in with `extra` fields and returns the `data` of the answer.
pub async fn sign_in(app: &Application, username: &str, extra: Value) -> Value {
    let mut body = json!({ "username": username, "password": PASSWORD });
    for (name, value) in extra.as_object().expect("fields") {
        body[name] = value.clone();
    }
    let answer = app.post(core("/login")).json(&body).await;
    answer.assert_ok();
    data(&answer)
}

/// The access token of a plain sign-in of `username`.
pub async fn token(app: &Application, username: &str) -> String {
    text(&sign_in(app, username, json!({})).await, "access_token")
}

/// `data` of an answer.
pub fn data(answer: &TestResponse) -> Value {
    body(answer)["data"].clone()
}

/// The answer as JSON.
pub fn body(answer: &TestResponse) -> Value {
    serde_json::from_str(&answer.text()).expect("a JSON answer")
}

/// The text field `name` of `value`.
pub fn text(value: &Value, name: &str) -> String {
    value[name]
        .as_str()
        .unwrap_or_else(|| panic!("no {name} in {value}"))
        .to_owned()
}

/// Asserts that `answer` refuses with `status` and `code` in the shape every refusal has.
#[track_caller]
pub fn assert_refused(answer: &TestResponse, status: u16, code: &str) {
    let body = body(answer);
    assert_eq!(
        (answer.status().as_u16(), body["code"].as_str()),
        (status, Some(code)),
        "{body}"
    );
    assert_eq!(body["error"], 1, "{body}");
    assert!(body["msg"].as_str().is_some_and(|msg| !msg.is_empty()), "{body}");
}

/// Asserts that `value` is what `docs/api/openapi.json` says of schema `name`: no other field, and each of its type.
#[track_caller]
pub fn assert_described(value: &Value, name: &str) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/api/openapi.json");
    let text = std::fs::read_to_string(path).expect("the description of the API");
    let document: Value = serde_json::from_str(&text).expect("JSON");
    let mut wrong = Vec::new();
    let schema = json!({ "$ref": format!("#/components/schemas/{name}") });
    check(&document, &schema, value, name, &mut wrong);
    assert!(wrong.is_empty(), "{wrong:#?}\n{value:#}");
}

/// Adds to `wrong` where `value`, found at `at`, is not what `schema` of `document` says.
fn check(document: &Value, schema: &Value, value: &Value, at: &str, wrong: &mut Vec<String>) {
    if let Some(target) = schema["$ref"].as_str() {
        let found = document
            .pointer(target.trim_start_matches('#'))
            .expect("the schema named");
        // A record that may be missing is told by its field, not by its schema.
        if !value.is_null() {
            check(document, found, value, at, wrong);
        }
        return;
    }
    let is = |kind: &Value| match kind.as_str() {
        Some("null") => value.is_null(),
        Some("string") => value.is_string(),
        Some("integer") => value.is_i64(),
        Some("number") => value.is_number(),
        Some("boolean") => value.is_boolean(),
        Some("array") => value.is_array(),
        Some("object") => value.is_object(),
        _ => false,
    };
    let fits = match &schema["type"] {
        Value::Array(kinds) => kinds.iter().any(is),
        kind => is(kind),
    };
    if !fits {
        wrong.push(format!("{at} is not {}: {value}", schema["type"]));
    }
    for item in value.as_array().into_iter().flatten() {
        check(document, &schema["items"], item, &format!("{at}[]"), wrong);
    }
    let Some(properties) = schema["properties"].as_object() else {
        return;
    };
    for (name, field) in value.as_object().into_iter().flatten() {
        match properties.get(name) {
            Some(property) => check(document, property, field, &format!("{at}.{name}"), wrong),
            None => wrong.push(format!("{at}.{name} is not described")),
        }
    }
}
