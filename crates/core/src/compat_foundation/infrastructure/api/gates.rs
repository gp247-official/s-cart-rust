//! What every API request passes, whoever sends it: the owner's switches, the limit per caller and the known applications.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-admin-switch
// @aidlc-story US-CMP-api-throttle-per-account
// @aidlc-story US-CMP-api-connection-key-hashing
// @aidlc-story US-CMP-api-deprecation-policy
// @aidlc-adr ADR-compat-foundation-api-route-seam

use laravel::http::middleware::Throttle;
use laravel::http::{Next, Request, Response, middleware};
use laravel::time::civil::Date;

use super::guard::ApiCaller;
use crate::compat_foundation::application::api::config::ApiConfig;
use crate::compat_foundation::application::api::connections;
use crate::compat_foundation::application::api::failure::ApiFailure;
use crate::compat_foundation::application::api::switches::{ApiState, CONNECTION_REQUIRED};

/// Name of the counter shared by every API route.
const BUCKET: &str = "gp247-api";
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

/// Counts the request for its account, or for its network while nobody is recognized: a made-up token opens no new count.
///
/// # Errors
///
/// `429` past the limit; cache failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-throttle-per-account
#[middleware]
pub async fn api_limit(request: Request, next: Next) -> laravel::Result<Response> {
    let caller = request.extension::<ApiCaller>().map_or_else(
        || format!("ip:{}", request.ip_network()),
        |caller| format!("{}:{}", caller.audience.as_str(), caller.owner_id),
    );
    let per_minute = laravel::config().section::<ApiConfig>().throttle.max(1);
    Throttle::per_minute(per_minute)
        .bucket(BUCKET)
        .by(caller)
        .handle(request, next)
        .await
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
