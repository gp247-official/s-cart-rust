use laravel::axum::http::HeaderName;
use laravel::config;
use laravel::config::cors::{Allowed, Cors};
use laravel::time::ToSpan;

/// Headers a browser application of another site may read, besides those every browser shows.
const EXPOSED: [&str; 9] = [
    "etag",
    "retry-after",
    "x-request-id",
    "x-ratelimit-limit",
    "x-ratelimit-remaining",
    "deprecation",
    "sunset",
    "link",
    "x-cart-token",
];

#[config::section]
fn cors() -> Cors {
    Cors {
        paths: vec!["api/*".to_owned()],
        methods: Allowed::Any,
        origins: Allowed::Any,
        origin_patterns: Vec::new(),
        headers: Allowed::Any,
        exposed_headers: EXPOSED.map(HeaderName::from_static).to_vec(),
        max_age: Some(10.minutes().into()),
        // WHY never true: the API answers a token, not the session of a browser, so any site may call it without being able
        // to act in the name of somebody signed in here.
        credentials: false,
    }
}
