//! What every API request passes, whoever sends it: the owner's switches, the limit per caller and the known applications.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-admin-switch
// @aidlc-story US-CMP-api-throttle-per-account
// @aidlc-story US-api-sync-write-throttle
// @aidlc-story US-CMP-api-connection-key-hashing
// @aidlc-story US-CMP-api-deprecation-policy
// @aidlc-story US-CMP-api-public-cache-control
// @aidlc-adr ADR-compat-foundation-api-route-seam

use laravel::http::middleware::Throttle;
use laravel::http::{Next, Request, Response, middleware};
use laravel::time::civil::Date;

use super::guard::ApiCaller;
use crate::compat_foundation::application::api::config::ApiConfig;
use crate::compat_foundation::application::api::connections;
use crate::compat_foundation::application::api::failure::ApiFailure;
use crate::compat_foundation::application::api::switches::{ApiState, CONNECTION_REQUIRED};
use crate::compat_foundation::application::minute_counter::{MinuteCounter, until_next_minute};

/// Networks counted within one minute.
const MAX_STRANGERS: usize = 50_000;
/// Times its limit a network is refused within a minute before nothing is looked up for it any more.
const PATIENCE: u32 = 4;
/// Longest header of an application's name or key that is looked at.
const HEADER_MAX: usize = 200;

/// Lets a request through while the API and its `group` are switched on.
///
/// # Errors
///
/// `404 api_disabled`; the settings cannot be read (nothing is opened then).
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
#[middleware]
pub async fn api_switched_on(mut request: Request, next: Next, group: &'static str) -> laravel::Result<Response> {
    let state = ApiState::read().await?;
    if !state.answers(group) {
        return Err(ApiFailure::DISABLED.into_error());
    }
    request.extensions_mut().insert(state);
    Ok(next.run(request).await)
}

/// Requests of this minute. Accounts are counted apart, so a flood of strangers never shuts one out.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-throttle-per-account
#[derive(Debug)]
pub struct ApiRequests {
    refused: MinuteCounter<String>,
    strangers: MinuteCounter<String>,
    accounts: MinuteCounter<String>,
    writes: MinuteCounter<String>,
}

impl Default for ApiRequests {
    fn default() -> Self {
        Self {
            refused: MinuteCounter::new(MAX_STRANGERS),
            strangers: MinuteCounter::new(MAX_STRANGERS),
            accounts: MinuteCounter::new(usize::MAX),
            writes: MinuteCounter::new(usize::MAX),
        }
    }
}

/// Turns a network away that goes on after it was refused many times this minute, before anything is looked up for it: one past every
/// limit must not cost the database more. Only requests without a known account are refused by network, so the accounts of an office
/// never use this up for each other.
///
/// # Errors
///
/// None of its own; the answer is `429`.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-throttle-per-account
#[middleware]
pub async fn api_flood_gate(request: Request, next: Next) -> laravel::Result<Response> {
    let second = laravel::now().timestamp().as_second();
    let network = request.ip_network().to_string();
    let requests = laravel::resolve::<ApiRequests>().await?;
    if requests.refused.reached(&network, patience(), second) {
        return Ok(ApiFailure::TOO_MANY
            .into_response()
            .with_header("retry-after", until_next_minute(second).to_string()));
    }
    Ok(next.run(request).await)
}

/// Refusals a network may collect within a minute.
fn patience() -> u32 {
    let limit = laravel::config().section::<ApiConfig>().throttle.max(1);
    limit.saturating_mul(PATIENCE)
}

/// Notes that `request`, of nobody known, was refused for asking too often.
///
/// # Errors
///
/// The container.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-throttle-per-account
pub async fn note_refused(request: &Request) -> laravel::Result<()> {
    let second = laravel::now().timestamp().as_second();
    let requests = laravel::resolve::<ApiRequests>().await?;
    let _left = requests
        .refused
        .take(request.ip_network().to_string(), patience(), second);
    Ok(())
}

/// Counts the request for its account, or for its network while nobody is recognized: a made-up token opens no new count.
///
/// # Errors
///
/// None of its own; past the limit the answer is `429`.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-throttle-per-account
#[middleware]
pub async fn api_limit(request: Request, next: Next) -> laravel::Result<Response> {
    let requests = laravel::resolve::<ApiRequests>().await?;
    let limit = laravel::config().section::<ApiConfig>().throttle.max(1);
    let second = laravel::now().timestamp().as_second();
    let left = match request.extension::<ApiCaller>() {
        Some(caller) => {
            let account = format!("{}:{}", caller.audience.as_str(), caller.owner_id);
            requests.accounts.take(account, limit, second)
        }
        None => {
            let left = requests.strangers.take(request.ip_network().to_string(), limit, second);
            if left.is_none() {
                note_refused(&request).await?;
            }
            left
        }
    };
    let answer = match left {
        Some(_) => next.run(request).await,
        None => ApiFailure::TOO_MANY
            .into_response()
            .with_header("retry-after", until_next_minute(second).to_string()),
    };
    if answer.headers().contains_key("x-ratelimit-limit") {
        // A smaller limit of the route itself was told already.
        return Ok(answer);
    }
    Ok(answer
        .with_header("x-ratelimit-limit", limit.to_string())
        .with_header("x-ratelimit-remaining", left.unwrap_or(0).to_string()))
}

/// Counts a change an administrator's account makes; what it reads passes. A tool caught in a loop does not hold up the site.
///
/// # Errors
///
/// `401` when nobody is signed in; past the limit the answer is `429`.
///
/// AI-DLC: unit api-sync · story US-api-sync-write-throttle
#[middleware]
pub async fn api_write_limit(request: Request, next: Next) -> laravel::Result<Response> {
    if request.method().is_safe() {
        return Ok(next.run(request).await);
    }
    let caller = request
        .extension::<ApiCaller>()
        .ok_or_else(|| ApiFailure::UNAUTHENTICATED.into_error())?;
    let account = format!("{}:{}", caller.audience.as_str(), caller.owner_id);
    let limit = laravel::config().section::<ApiConfig>().write_throttle.max(1);
    let second = laravel::now().timestamp().as_second();
    let left = laravel::resolve::<ApiRequests>()
        .await?
        .writes
        .take(account, limit, second);
    let answer = match left {
        Some(_) => next.run(request).await,
        None => ApiFailure::TOO_MANY
            .into_response()
            .with_header("retry-after", until_next_minute(second).to_string()),
    };
    Ok(answer
        .with_header("x-ratelimit-limit", limit.to_string())
        .with_header("x-ratelimit-remaining", left.unwrap_or(0).to_string()))
}

/// Limits what a network may do about accounts it is not signed in to: open one, have a link sent, set a password with one.
/// Counted in the shared cache: these are few, and every web process must know of them.
///
/// # Errors
///
/// `429` past the limit; cache failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-register
#[middleware]
pub async fn api_account_limit(request: Request, next: Next) -> laravel::Result<Response> {
    let per_minute = laravel::config().section::<ApiConfig>().account_throttle.max(1);
    let network = request.ip_network().to_string();
    Throttle::per_minute(per_minute)
        .bucket("gp247-api-account")
        .by(network)
        .handle(request, next)
        .await
}

/// Lets nobody through whose token was not recognized.
///
/// # Errors
///
/// `401 unauthenticated`.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
#[middleware]
pub async fn api_signed_in(request: Request, next: Next) -> laravel::Result<Response> {
    if request.extension::<ApiCaller>().is_none() {
        return Err(ApiFailure::UNAUTHENTICATED.into_error());
    }
    Ok(next.run(request).await)
}

/// Lets only known applications through when the owner asks for it (`apiconnection` and `apikey` headers).
///
/// # Errors
///
/// `401 api_connection_invalid`; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-connection-key-hashing
#[middleware]
pub async fn api_known_application(request: Request, next: Next) -> laravel::Result<Response> {
    let state = match request.extension::<ApiState>() {
        Some(read) => read.clone(),
        None => ApiState::read().await?,
    };
    if state.is_on(CONNECTION_REQUIRED) {
        let sent = |name: &str| {
            request
                .header(name)
                .filter(|value| value.len() <= HEADER_MAX)
                .unwrap_or_default()
                .to_owned()
        };
        if !connections::admits(&sent("apiconnection"), &sent("apikey")).await? {
            return Err(ApiFailure::CONNECTION.into_error());
        }
    }
    Ok(next.run(request).await)
}

/// Lets a shared cache keep the answer of a route that answers everybody the same. An answer to somebody who sent a token,
/// or from a site that only answers applications it knows, is never kept: the cache would hand it to those it was not for.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-public-cache-control
#[middleware]
pub async fn api_shared_cache(request: Request, next: Next) -> laravel::Result<Response> {
    let guarded = match request.extension::<ApiState>() {
        Some(state) => state.is_on(CONNECTION_REQUIRED),
        None => ApiState::read().await?.is_on(CONNECTION_REQUIRED),
    };
    let personal = guarded || request.header("authorization").is_some();
    let response = next.run(request).await;
    if personal {
        return Ok(response.with_header("cache-control", "private, no-store"));
    }
    if !response.status().is_success() {
        return Ok(response);
    }
    let seconds = laravel::config().section::<ApiConfig>().public_max_age;
    Ok(response
        .with_header("cache-control", format!("public, max-age={seconds}"))
        .with_header("vary", "Authorization"))
}

/// The end of a route or of a way to call it.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-deprecation-policy
#[derive(Debug, Clone, Copy)]
pub struct Deprecation {
    /// Day it was announced.
    pub since: Date,
    /// Day it stops answering, once that is decided.
    pub sunset: Option<Date>,
    /// Address of the page telling what to use instead.
    pub guide: &'static str,
}

impl Deprecation {
    /// The headers telling applications (RFC 9745, RFC 8594).
    fn headers(&self) -> Vec<(&'static str, String)> {
        let start = |day: Date| day.in_tz("UTC").ok();
        let mut headers = Vec::with_capacity(3);
        if let Some(since) = start(self.since) {
            headers.push(("deprecation", format!("@{}", since.timestamp().as_second())));
        }
        if let Some(sunset) = self.sunset.and_then(start) {
            headers.push(("sunset", sunset.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string()));
        }
        headers.push(("link", format!("<{}>; rel=\"deprecation\"", self.guide)));
        headers
    }
}

/// Tells every caller of a route that it is going away, whatever the route answers.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-deprecation-policy
#[middleware]
pub async fn deprecated(request: Request, next: Next, end: Deprecation) -> Response {
    let mut response = next.run(request).await;
    for (name, value) in end.headers() {
        response = response.with_header(name, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use laravel::time::civil::date;

    #[test]
    fn a_deprecated_route_tells_since_when_until_when_and_what_instead() {
        let end = Deprecation {
            since: date(2027, 1, 1),
            sunset: Some(date(2028, 1, 1)),
            guide: "https://example.com/api#orders",
        };
        assert_eq!(
            end.headers(),
            [
                ("deprecation", "@1798761600".to_owned()),
                ("sunset", "Sat, 01 Jan 2028 00:00:00 GMT".to_owned()),
                (
                    "link",
                    "<https://example.com/api#orders>; rel=\"deprecation\"".to_owned()
                ),
            ]
        );
        let open = Deprecation { sunset: None, ..end };
        assert_eq!(open.headers().len(), 2);
    }
}
