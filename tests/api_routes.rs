//! Feature-Test: on the whole application every route of the API has its gates, and browsers of other sites may call it
//! without the cookies of this one.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-package-route-registration
// @aidlc-story US-RBAC-api-route-permission
// @aidlc-story US-CMP-api-error-contract
// @aidlc-adr ADR-compat-foundation-api-route-seam

use gp247_core::compat_foundation::infrastructure::api::route_check::unguarded_api_routes;
use laravel::axum::http::Method;
use laravel::testing::prelude::*;

/// No crate or plugin mounts a route past the gates.
#[laravel::test]
async fn every_api_route_of_the_application_has_its_gates(app: Application) {
    assert_eq!(unguarded_api_routes(app.routes()), Vec::<String>::new());
    let api = app
        .routes()
        .iter()
        .filter(|route| route.uri.starts_with("/api/v2/"))
        .count();
    assert!(api >= 6, "the routes are there");
}

/// Unknown addresses of the API never open a page of the shop.
#[laravel::test]
async fn an_unknown_api_address_answers_like_the_api(app: Application) {
    let answer = app.get("/api/v2/front/nothing").await;
    answer.assert_not_found();
    assert_eq!(answer.json()["code"], "not_found");
    assert!(answer.headers().get("set-cookie").is_none());
}

/// A browser asks first; the answer allows the token header, names what may be read, and never allows cookies.
#[laravel::test]
async fn another_site_may_call_the_api_but_not_with_cookies(app: Application) {
    let asked = app
        .request(Method::OPTIONS, "/api/v2/core/info")
        .header("origin", "https://app.example.com")
        .header("access-control-request-method", "GET")
        .header("access-control-request-headers", "authorization")
        .await;
    assert!(asked.status().is_success(), "{}", asked.status());
    asked
        .assert_header("access-control-allow-origin", "*")
        .assert_header("access-control-max-age", "600");
    assert!(asked.headers().get("access-control-allow-credentials").is_none());
    let answer = app
        .get("/api/v2/front/nothing")
        .header("origin", "https://app.example.com")
        .await;
    answer.assert_header_contains("access-control-expose-headers", "x-request-id");
    answer.assert_header_contains("access-control-expose-headers", "x-cart-token");
    assert!(answer.headers().get("access-control-allow-credentials").is_none());
}
