//! Framework behaviour the application relies on, checked again at every framework upgrade:
//! unknown API URIs and wrong API methods answer JSON, the web fallback serves only `GET` / `HEAD`, routes match by method
//! (since 0.4), and rate limits count an IPv6 network as one visitor (since 0.5).

use laravel::axum::http::Method;
use laravel::testing::prelude::*;

/// An unknown URI under the API prefix answers a JSON `404`, not the HTML error page.
#[laravel::test]
async fn an_unknown_api_uri_answers_a_json_404(app: Application) {
    app.get("/api/missing")
        .await
        .assert_not_found()
        .assert_json(json!({ "message": "Not Found" }));
}

/// The application with an API route: it has none of its own yet.
fn with_ping() -> Application {
    app::testing::configure()
        .with_routing(|routing, _| {
            routing.api(|route: &mut laravel::routing::Router| {
                route.get("/ping", async || "pong");
            });
        })
        .create()
}

/// Nobody is told which version of the framework the site runs on.
#[laravel::test]
async fn the_api_does_not_tell_the_version_of_the_framework(app: Application) {
    app.get("/api/version").await.assert_not_found();
}

/// A wrong method on an API route answers a JSON `405`.
#[laravel::test(app = with_ping)]
async fn a_wrong_method_on_an_api_route_answers_a_json_405(app: Application) {
    app.post("/api/ping")
        .await
        .assert_status(405)
        .assert_json(json!({ "message": "Method Not Allowed" }));
}

/// A form posted to a page that does not exist gets `404`, not the CSRF `403`, because fallbacks serve only reads.
#[laravel::test]
async fn a_form_posted_to_an_unknown_page_gets_a_404(app: Application) {
    // WHY two segments: one-segment paths belong to the storefront's `GET /{alias}` route (CMS pages), so a POST
    // there is a wrong method on a known route, not an unknown page.
    app.post("/no-such/page")
        .header("sec-fetch-site", "cross-site")
        .await
        .assert_not_found();
    app.get("/no-such/page").await.assert_not_found();
    app.get("/no-such-page").await.assert_not_found();
    app.post("/no-such-page")
        .header("sec-fetch-site", "cross-site")
        .await
        .assert_status(405);
}

/// Routes match by method (Laravel for Rust 0.4): a `GET` to a path that only takes `POST` reaches the storefront's
/// `GET /{alias}` page route instead of a `405`, and `HEAD` reaches the `GET` route.
#[laravel::test(app = with_ping)]
async fn routes_match_by_method(app: Application) {
    app.get("/cart_clear").await.assert_not_found();
    app.request(Method::HEAD, "/api/ping").await.assert_ok();
}

/// What a rate limited page says is left to a visitor from `ip` after this request.
async fn left(app: &Application, ip: &str) -> u32 {
    let ip: std::net::IpAddr = ip.parse().expect("an address");
    let answer = app.get("/address/schema?country=VN").with_ip(ip).await;
    let left = answer
        .headers()
        .get("x-ratelimit-remaining")
        .expect("a rate limited page");
    left.to_str().expect("text").parse().expect("a number")
}

/// Rate limits count an IPv6 visitor by network (Laravel for Rust 0.5), because one connection owns a whole `/64`; IPv4
/// visitors stay one by one.
#[laravel::test]
async fn a_rate_limit_counts_an_ipv6_network_as_one_visitor(app: Application) {
    let first = left(&app, "2001:db8:1:2::1").await;
    assert_eq!(left(&app, "2001:db8:1:2:ffff::9").await, first - 1, "same network");
    assert_eq!(left(&app, "2001:db8:1:3::1").await, first, "another network");
    assert_eq!(left(&app, "192.0.2.1").await, first);
    assert_eq!(left(&app, "192.0.2.2").await, first, "another IPv4 visitor");
}

/// JSON nested `layers` × 120 deep behind the private key serde_json gives raw values: the way past its limit of 128
/// levels in RUSTSEC-2026-0650.
fn hidden_nesting(layers: usize) -> String {
    (0..layers).fold("1".to_string(), |inner, _| {
        let text = format!("{}{inner}{}", "[".repeat(120), "]".repeat(120))
            .replace('\\', "\\u005c")
            .replace('"', "\\u0022");
        format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#)
    })
}

/// A form posted as JSON nested far too deep is answered: running out of stack would end the server for every visitor.
#[laravel::test]
async fn a_form_with_hidden_nesting_is_answered(app: Application) {
    let nested = hidden_nesting(400);
    for body in [format!(r#"{{"email":{nested}}}"#), nested] {
        let answer = app
            .post("/customer/login")
            .header("content-type", "application/json")
            .header("sec-fetch-site", "same-origin")
            .body(body)
            .await;
        assert!(answer.status().as_u16() < 500, "{}", answer.status());
    }
}

/// The JSON parser itself refuses that nesting: webhooks and answers of external services are read with it.
#[test]
fn the_json_parser_refuses_hidden_nesting() {
    // WHY a small stack: a parser that follows the nesting runs out of it whatever the platform gives a thread.
    let parsed = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| serde_json::from_str::<serde_json::Value>(&hidden_nesting(400)).is_err())
        .expect("a thread")
        .join()
        .expect("no panic");
    assert!(parsed, "refused as too deep");
}
