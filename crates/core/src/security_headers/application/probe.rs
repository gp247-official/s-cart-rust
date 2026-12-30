//! Reads the headers a visitor really receives from the site address, after every web server, proxy and CDN in front
//! of the application. Runs only when the operator asks for it (`gp247:doctor --probe-headers`).
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-doctor-checks
// @aidlc-story US-security-headers-respect-server
// @aidlc-adr ADR-security-headers-doctor-checks-and-probe

use laravel::http::client::reqwest::redirect::{Attempt, Policy};
use laravel::http::client::{self, Client};
use laravel::prelude::*;

use super::settings::is_https;
use crate::security_headers::domain::policy::HeaderPolicy;
use crate::security_headers::domain::probe::{ProbeFinding, compare};

/// Longest wait for the site's answer.
const PROBE_TIMEOUT_SECS: i64 = 5;
/// Redirects followed, and only to the same host (`http://` to `https://`, a trailing slash).
const MAX_SAME_HOST_REDIRECTS: usize = 1;

/// What the probe found.
///
/// AI-DLC: unit security-headers · story US-security-headers-doctor-checks
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// The page was read; the differences from the policy (empty: as configured).
    Checked {
        /// Address that answered.
        url: String,
        /// Differences.
        findings: Vec<ProbeFinding>,
    },
    /// No answer (network refused, timeout, invalid address): not an error of the site.
    Unreachable(String),
}

/// Asks `url` for its page and compares the headers with `policy` (`None`: the emergency switch is set).
///
/// AI-DLC: unit security-headers · story US-security-headers-doctor-checks
pub async fn probe(url: &str, policy: Option<&HeaderPolicy>) -> ProbeOutcome {
    let response = match probe_client().get(url).await {
        Ok(response) => response,
        Err(error) => return ProbeOutcome::Unreachable(unreachable_reason(&error)),
    };
    let answered = without_credentials(response.url());
    if response.redirect() {
        // WHY: a redirect to another host (apex to www, a CDN) is not the page; its headers would read as missing.
        let target = response
            .header("location")
            .map_or_else(String::new, without_credentials);
        return ProbeOutcome::Unreachable(format!(
            "{answered} redirects to {target}; set APP_URL to the address that answers"
        ));
    }
    let received: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    let findings = compare(policy, &received, is_https(&answered));
    ProbeOutcome::Checked {
        url: answered,
        findings,
    }
}

/// `url` without a `user:password@` part, safe to print.
pub fn without_credentials(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(authority_end);
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    format!("{scheme}://{host}{path}")
}

/// Short reason for an unanswered probe, without the internals of the error.
fn unreachable_reason(error: &client::Error) -> String {
    match error {
        client::Error::Connection(inner) if inner.is_timeout() => {
            format!("no answer within {PROBE_TIMEOUT_SECS} seconds")
        }
        client::Error::Connection(_) => "the site could not be reached".to_owned(),
        _ => "the site address could not be asked".to_owned(),
    }
}

/// Client with a short timeout that follows one redirect, only on the same host.
fn probe_client() -> Client {
    Client::new()
        .timeout(PROBE_TIMEOUT_SECS.seconds())
        .user_agent("GP247-Doctor/1")
        .configure_transport(|transport| transport.redirect(Policy::custom(same_host_once)))
}

/// Follows a redirect only while it stays on the host first asked, at most once.
fn same_host_once(attempt: Attempt<'_>) -> laravel::http::client::reqwest::redirect::Action {
    let first_host = attempt.previous().first().and_then(|url| url.host_str());
    if may_follow(first_host, attempt.url().host_str(), attempt.previous().len()) {
        attempt.follow()
    } else {
        attempt.stop()
    }
}

/// Whether a redirect to `next_host`, after `hops` requests that started on `first_host`, is followed.
fn may_follow(first_host: Option<&str>, next_host: Option<&str>, hops: usize) -> bool {
    first_host.is_some() && first_host == next_host && hops <= MAX_SAME_HOST_REDIRECTS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_redirect_on_the_same_host_is_followed() {
        assert!(may_follow(Some("shop.test"), Some("shop.test"), 1));
        assert!(!may_follow(Some("shop.test"), Some("shop.test"), 2));
        assert!(!may_follow(Some("shop.test"), Some("www.shop.test"), 1));
        assert!(!may_follow(None, None, 1));
    }

    #[test]
    fn credentials_never_reach_the_report() {
        assert_eq!(
            without_credentials("https://user:secret@shop.test/a?b=1"),
            "https://shop.test/a?b=1"
        );
        assert_eq!(without_credentials("https://shop.test"), "https://shop.test");
        assert_eq!(without_credentials("/relative"), "/relative");
    }
}
