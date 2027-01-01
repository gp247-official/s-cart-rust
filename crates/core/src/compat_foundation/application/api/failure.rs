//! A refused API request: its HTTP status, a code for programs and a message for the developer of the application.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-error-contract
// @aidlc-adr ADR-compat-foundation-api-route-seam

use laravel::http::{IntoResponse, Response};
use laravel::prelude::Json;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

/// Why a request was refused, for the cases a plain HTTP status does not tell apart.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-error-contract
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ApiFailure {
    status: u16,
    code: &'static str,
    message: &'static str,
}

impl ApiFailure {
    /// Nobody, or nobody any more, is signed in with the token. One answer for every reason, so it tells nothing about
    /// the account.
    pub const UNAUTHENTICATED: Self = Self::new(401, "unauthenticated", "Unauthenticated");
    /// The account may not do this.
    pub const FORBIDDEN: Self = Self::new(403, "forbidden", "Forbidden");
    /// The record does not exist, or is not the caller's to see.
    pub const NOT_FOUND: Self = Self::new(404, "not_found", "Not found");
    /// The owner switched this part of the API off.
    pub const DISABLED: Self = Self::new(404, "api_disabled", "This API is disabled on this site");
    /// The site only answers applications it knows, and this is not one.
    pub const CONNECTION: Self = Self::new(
        401,
        "api_connection_invalid",
        "The apiconnection and apikey headers name no active connection",
    );
    /// The caller asked too often this minute.
    pub const TOO_MANY: Self = Self::new(429, "too_many_attempts", "Too many requests");
    /// Too many sign-ins or guesses; the `Retry-After` header tells how long to wait.
    pub const TOO_MANY_SIGN_INS: Self = Self::new(
        429,
        "too_many_attempts",
        "Too many login attempts; try again after the time in Retry-After",
    );
    /// The account must choose a new password first.
    pub const PASSWORD_CHANGE: Self = Self::new(
        403,
        "password_change_required",
        "Choose a new password on the admin screen first",
    );
    /// The session was renewed too often within an hour.
    pub const RENEWED_TOO_OFTEN: Self = Self::new(
        429,
        "too_many_attempts",
        "This session was renewed too often; try again in an hour",
    );
    /// The refresh token is unknown, expired or signed out.
    pub const REFRESH_INVALID: Self = Self::new(401, "refresh_token_invalid", "The refresh token is not valid");
    /// The refresh token was exchanged before; its session is signed out.
    pub const REFRESH_REUSED: Self = Self::new(
        401,
        "refresh_token_reused",
        "The refresh token was used before; the session is signed out",
    );
    /// The same refresh token is being exchanged by another request.
    pub const REFRESH_IN_PROGRESS: Self = Self::new(
        409,
        "refresh_in_progress",
        "The refresh token was just used; use the tokens of that answer",
    );

    /// A refusal of a crate or plugin of its own.
    pub const fn new(status: u16, code: &'static str, message: &'static str) -> Self {
        Self { status, code, message }
    }

    /// The code applications branch on.
    pub const fn code(&self) -> &'static str {
        self.code
    }

    /// The refusal as the error of a handler or middleware.
    ///
    /// WHY not `From`: every error type turns into a `500` by itself, so `?` on a refusal would hide its status.
    #[track_caller]
    pub fn into_error(self) -> laravel::Error {
        laravel::Error::new(self.status, self)
    }

    /// The refusal as an answer, for a middleware that must mark it.
    pub fn into_response(self) -> Response {
        self.into_response_with(Value::Null)
    }

    /// The refusal as an answer that also tells `more`, the entries of an object, next to the code and the message.
    pub fn into_response_with(self, more: Value) -> Response {
        let mut told = body(self.code, self.message);
        if let (Value::Object(told), Value::Object(more)) = (&mut told, more) {
            more.into_iter().for_each(|(name, value)| {
                told.entry(name).or_insert(value);
            });
        }
        Json(told)
            .into_response()
            .with_status(self.status)
            .with_header("cache-control", "private, no-store")
    }
}

/// Body of a refused request.
fn body(code: &str, message: &str) -> Value {
    json!({ "error": 1, "msg": message, "code": code })
}

/// Code and message of an answer that only has its status.
const fn of_status(status: u16) -> (&'static str, &'static str) {
    match status {
        401 => ("unauthenticated", "Unauthenticated"),
        403 => ("forbidden", "Forbidden"),
        404 => ("not_found", "Not found"),
        405 => ("method_not_allowed", "Method not allowed"),
        422 => ("validation_failed", "The given data was invalid"),
        429 => ("too_many_attempts", "Too many requests"),
        500.. => ("server_error", "Server error"),
        _ => ("http_error", "Request failed"),
    }
}

/// Body for `error`, answered with `status`. What the error itself says stays in the log: it may name tables, records or
/// addresses inside the site.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-error-contract
pub fn error_body(status: u16, error: &laravel::Error) -> Value {
    if let Some(failure) = error.downcast_ref::<ApiFailure>() {
        return body(failure.code, failure.message);
    }
    let (code, message) = of_status(status);
    let mut body = body(code, message);
    if let Some(invalid) = error.downcast_ref::<InvalidInput>() {
        body["errors"] = json!(invalid);
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_keeps_its_own_status_and_code() {
        let error = ApiFailure::REFRESH_IN_PROGRESS.into_error();
        assert_eq!(error.status().as_u16(), 409);
        let body = error_body(409, &error);
        assert_eq!(
            (&body["error"], &body["code"]),
            (&json!(1), &json!("refresh_in_progress"))
        );
    }

    #[test]
    fn what_an_error_says_never_reaches_the_application() {
        for (status, code) in [
            (401, "unauthenticated"),
            (403, "forbidden"),
            (404, "not_found"),
            (405, "method_not_allowed"),
            (409, "http_error"),
            (429, "too_many_attempts"),
            (500, "server_error"),
            (503, "server_error"),
        ] {
            let error = laravel::abort_with(status, "relation gp247_admin_user is locked");
            let body = error_body(status, &error);
            assert_eq!(body["code"], code);
            assert!(!body.to_string().contains("gp247_admin_user"), "{body}");
        }
    }

    #[test]
    fn refused_fields_are_listed_by_name() {
        let mut invalid = InvalidInput::new();
        invalid.add("username", "The username is required.");
        let body = error_body(422, &laravel::Error::from(invalid));
        assert_eq!(body["code"], "validation_failed");
        assert_eq!(body["errors"]["username"], json!(["The username is required."]));
    }
}
