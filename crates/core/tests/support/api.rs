//! Calls to the administrators' API and what their answers hold.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract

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
