//! Every refusal under `/api/v2` in one shape. Done where the application renders errors, not in a middleware, because an
//! unknown address and a wrong method never reach the middleware of a route.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-error-contract
// @aidlc-adr ADR-compat-foundation-api-route-seam

use laravel::container::Registrar;
use laravel::prelude::Json;

use super::mount::{API_PREFIX, VERSION_PREFIX};
use crate::compat_foundation::application::api::failure::error_body;

/// Where programs of the core connect to outside a version, below the API.
const UNVERSIONED: &str = "/core";

/// Whether `path` belongs to API v2. The application's own routes under `/api` keep the framework's shape.
pub fn is_api_path(path: &str) -> bool {
    path.strip_prefix(API_PREFIX)
        .and_then(|rest| rest.strip_prefix(VERSION_PREFIX))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether errors at `path` are told in the API's shape: those of API v2, and those below the addresses programs of the core connect
/// to outside a version (MCP).
fn speaks_api(path: &str) -> bool {
    is_api_path(path)
        || path
            .strip_prefix(API_PREFIX)
            .and_then(|rest| rest.strip_prefix(UNVERSIONED))
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Writes the errors of API v2 as `{"error": 1, "msg": …, "code": …}`; the status and headers stay.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-error-contract
pub fn register(app: &mut Registrar) {
    app.errors().respond(|response, error, request| {
        if !speaks_api(request.path()) {
            return response;
        }
        let status = response.status().as_u16();
        // WHY: a shared cache may keep a `404` that says nothing about it, and the product may be there a minute later.
        let answer = response
            .with_body(Json(error_body(status, error)))
            .with_header("cache-control", "private, no-store");
        if status == 401 {
            answer.with_header("www-authenticate", "Bearer")
        } else {
            answer
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_below_the_version_are_the_api() {
        assert!(is_api_path("/api/v2") && is_api_path("/api/v2/core/login"));
        assert!(speaks_api("/api/core/mcp") && speaks_api("/api/v2/front/meta") && !is_api_path("/api/core/mcp"));
        assert!(!speaks_api("/api/core") && !speaks_api("/api/corex/y") && !speaks_api("/core/mcp"));
        assert!(!is_api_path("/api/v20/x") && !is_api_path("/api/other") && !is_api_path("/v2/api"));
    }
}
