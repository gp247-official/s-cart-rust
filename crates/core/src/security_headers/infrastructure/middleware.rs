//! Global middleware adding the security headers a response is missing (S-Cart PHP `SecurityHeadersMiddleware`). It
//! replaces the framework's `SecurityHeaders` and sits outside every middleware of the providers, so it runs last on the
//! way back and sees each header handlers, plugins and other middleware already set.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-defaults
// @aidlc-story US-security-headers-respect-server
// @aidlc-story US-security-headers-hsts-opt-in
// @aidlc-adr ADR-security-headers-global-policy-middleware

use laravel::http::{HeaderMap, HeaderValue, Next, header, middleware};
use laravel::prelude::*;

use crate::security_headers::application::settings::current;
use crate::security_headers::domain::policy::{HeaderPolicy, ResponseKind};

/// Adds the headers of the policy in force that the response does not carry yet. HSTS only when the request arrived
/// over HTTPS (behind a trusted proxy, its forwarded headers decide).
///
/// AI-DLC: unit security-headers · story US-security-headers-defaults
#[middleware]
pub async fn security_headers(request: Request, next: Next) -> laravel::Result<Response> {
    let secure = request.is_secure();
    let mut response = next.run(request).await;
    let policy = current().await;
    apply(&policy, response.headers_mut(), secure);
    Ok(response)
}

/// Adds to `headers` every header of `policy` for the kind of response they describe, keeping any header already there
/// (never a second copy, never another value).
///
/// AI-DLC: unit security-headers · story US-security-headers-respect-server
pub fn apply(policy: &HeaderPolicy, headers: &mut HeaderMap, secure: bool) {
    let text = |name| headers.get(name).and_then(|v: &HeaderValue| v.to_str().ok());
    let kind = ResponseKind::of(text(header::CONTENT_TYPE), text(header::CONTENT_DISPOSITION));
    for (security_header, value) in policy.headers_for(kind, secure) {
        let Ok(value) = HeaderValue::from_str(&value) else {
            // WHY: values come from fixed templates; this cannot happen, but a broken value must never break a page.
            tracing::error!(
                header = security_header.name(),
                "security header value is not a valid header value"
            );
            continue;
        };
        headers.entry(security_header.name()).or_insert(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security_headers::domain::hsts::HstsSetting;

    fn page() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        headers
    }

    #[test]
    fn a_header_already_set_is_kept_as_it_is() {
        let mut headers = page();
        headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
        apply(&HeaderPolicy::conservative(), &mut headers, false);
        assert_eq!(headers.get_all("x-frame-options").iter().count(), 1);
        assert_eq!(headers["x-frame-options"], "DENY");
        assert_eq!(headers["x-content-type-options"], "nosniff");
    }

    #[test]
    fn hsts_is_added_only_for_a_secure_request() {
        let hsts = HstsSetting::new(true, 300, false, false, true).expect("valid");
        let policy = HeaderPolicy::new(true, true, true, true, hsts);
        let mut plain = page();
        apply(&policy, &mut plain, false);
        assert!(plain.get("strict-transport-security").is_none());
        let mut secure = page();
        apply(&policy, &mut secure, true);
        assert_eq!(secure["strict-transport-security"], "max-age=300");
    }

    #[test]
    fn a_download_gets_only_nosniff() {
        let mut headers = page();
        headers.insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment; filename=a.csv"),
        );
        apply(&HeaderPolicy::conservative(), &mut headers, false);
        assert!(headers.get("x-frame-options").is_none() && headers.get("referrer-policy").is_none());
        assert_eq!(headers["x-content-type-options"], "nosniff");
    }
}
