//! An ERP that calls the administrators' REST API with an account of the site.
// @aidlc-unit api-admin-write

use gp247_core::compat_foundation::application::api::switches::{CORE, turn};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// Password of the accounts [`super::admin::admin`] makes.
const PASSWORD: &str = "Correct-Horse-9";

/// A program signed in with an account of the site.
#[derive(Clone)]
pub struct Erp {
    pub app: Application,
    pub token: String,
}

/// Every refusal has this shape.
#[track_caller]
pub fn refused(answer: &TestResponse, status: u16, code: &str) -> Value {
    let body: Value = serde_json::from_str(&answer.text()).expect("a JSON answer");
    assert_eq!(
        (answer.status().as_u16(), body["code"].as_str()),
        (status, Some(code)),
        "{body}"
    );
    body
}

/// `data` of an answer that went well.
#[track_caller]
pub fn done(answer: &TestResponse) -> Value {
    let body: Value = serde_json::from_str(&answer.text()).expect("a JSON answer");
    assert_eq!(answer.status().as_u16(), 200, "{body}");
    body["data"].clone()
}

impl Erp {
    /// Signs in as `username`, in a site whose administrators' API is open.
    pub async fn of(app: &Application, username: &str) -> Self {
        assert!(turn(CORE, true).await.expect("open the API"));
        let answer = app
            .post("/api/v2/core/login")
            .json(json!({ "username": username, "password": PASSWORD }))
            .await;
        Self {
            app: app.clone(),
            token: done(&answer)["access_token"].as_str().expect("a token").to_owned(),
        }
    }

    /// Sends `body` to `path`, with `key` when there is one.
    pub async fn send(&self, method: &str, path: &str, key: Option<&str>, body: Value) -> TestResponse {
        let mut request = self
            .app
            .request(method.parse().expect("a method"), format!("/api/v2/core{path}"))
            .token(&self.token);
        if let Some(key) = key {
            request = request.header("idempotency-key", key);
        }
        request.json(body).await
    }

    /// Posts `body` to `path` without a key.
    pub async fn post(&self, path: &str, body: Value) -> TestResponse {
        self.send("POST", path, None, body).await
    }

    /// Changes the record at `path`.
    pub async fn patch(&self, path: &str, body: Value) -> TestResponse {
        self.send("PATCH", path, None, body).await
    }
}
