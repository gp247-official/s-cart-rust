//! Comparing the headers a visitor really receives with the policy (S-Cart PHP `LiveHeaderProbe` rules): only that shows
//! headers a web server or CDN adds after the application.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-doctor-checks
// @aidlc-story US-security-headers-respect-server
// @aidlc-adr ADR-security-headers-doctor-checks-and-probe

use std::fmt;

use super::policy::{HeaderPolicy, ResponseKind, SecurityHeader};

/// One difference between the headers received and the policy.
///
/// AI-DLC: unit security-headers · story US-security-headers-doctor-checks
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeFinding {
    /// The policy sends the header but the visitor did not receive it.
    Missing(SecurityHeader),
    /// The visitor received the header more than once (the application and a web server / CDN both send it).
    Duplicated(SecurityHeader),
    /// The visitor received a header the policy switched off (a web server / CDN adds it).
    Unexpected(SecurityHeader),
    /// The visitor received another value than the policy's (a web server / CDN replaced it).
    Different {
        /// The header.
        header: SecurityHeader,
        /// What the visitor received.
        received: String,
    },
}

impl fmt::Display for ProbeFinding {
    /// One English line for the doctor.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(h) => write!(f, "{} is missing", h.display_name()),
            Self::Duplicated(h) => write!(f, "{} is sent more than once", h.display_name()),
            Self::Unexpected(h) => write!(f, "{} is switched off but still sent", h.display_name()),
            Self::Different { header, received } => {
                write!(
                    f,
                    "{} is \"{received}\" instead of the configured value",
                    header.display_name()
                )
            }
        }
    }
}

/// Differences between `received` (every header line of the page, name and value) and what `policy` sends on a page
/// (`secure` when the page was asked over HTTPS). `policy` is `None` while the application sends no header (emergency
/// switch): then every security header received comes from elsewhere.
///
/// AI-DLC: unit security-headers · story US-security-headers-doctor-checks
pub fn compare(policy: Option<&HeaderPolicy>, received: &[(String, String)], secure: bool) -> Vec<ProbeFinding> {
    let mut findings = Vec::new();
    for header in SecurityHeader::ALL {
        let values: Vec<&str> = received
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(header.name()))
            .map(|(_, value)| value.trim())
            .collect();
        let expected = policy.and_then(|p| p.value_for(header, ResponseKind::Html, secure));
        let switched_off = policy.is_none_or(|p| !p.is_on(header));
        match (expected, values.as_slice()) {
            (Some(_), []) => findings.push(ProbeFinding::Missing(header)),
            (_, [_, _, ..]) => findings.push(ProbeFinding::Duplicated(header)),
            (Some(value), [one]) if !one.eq_ignore_ascii_case(&value) => findings.push(ProbeFinding::Different {
                header,
                received: (*one).to_owned(),
            }),
            (None, [_]) if switched_off => findings.push(ProbeFinding::Unexpected(header)),
            _ => {}
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security_headers::domain::hsts::HstsSetting;

    fn page(policy: &HeaderPolicy, secure: bool) -> Vec<(String, String)> {
        policy
            .headers_for(ResponseKind::Html, secure)
            .into_iter()
            .map(|(h, v)| (h.display_name().to_owned(), v))
            .collect()
    }

    #[test]
    fn a_page_sent_as_configured_has_no_finding() {
        let policy = HeaderPolicy::conservative();
        assert!(compare(Some(&policy), &page(&policy, false), false).is_empty());
    }

    #[test]
    fn missing_duplicated_and_different_headers_are_reported() {
        let policy = HeaderPolicy::conservative();
        let mut received = page(&policy, false);
        received.retain(|(n, _)| n != "Referrer-Policy");
        received.push(("x-content-type-options".to_owned(), "nosniff".to_owned()));
        for entry in &mut received {
            if entry.0 == "X-Frame-Options" {
                entry.1 = "DENY".to_owned();
            }
        }
        assert_eq!(
            compare(Some(&policy), &received, false),
            [
                ProbeFinding::Different {
                    header: SecurityHeader::FrameOptions,
                    received: "DENY".to_owned()
                },
                ProbeFinding::Duplicated(SecurityHeader::ContentTypeOptions),
                ProbeFinding::Missing(SecurityHeader::ReferrerPolicy),
            ]
        );
    }

    #[test]
    fn a_switched_off_header_that_still_arrives_comes_from_elsewhere() {
        let policy = HeaderPolicy::new(false, true, true, true, HstsSetting::default());
        let mut received = page(&policy, false);
        received.push(("X-Frame-Options".to_owned(), "SAMEORIGIN".to_owned()));
        assert_eq!(
            compare(Some(&policy), &received, false),
            [ProbeFinding::Unexpected(SecurityHeader::FrameOptions)]
        );
    }

    #[test]
    fn with_the_emergency_switch_every_received_header_is_unexpected() {
        let received = vec![("X-Content-Type-Options".to_owned(), "nosniff".to_owned())];
        assert_eq!(
            compare(None, &received, true),
            [ProbeFinding::Unexpected(SecurityHeader::ContentTypeOptions)]
        );
        assert!(compare(None, &[], true).is_empty());
    }

    #[test]
    fn hsts_is_expected_only_over_https() {
        let hsts = HstsSetting::new(true, 300, false, false, true).expect("valid");
        let policy = HeaderPolicy::new(true, true, true, true, hsts);
        let plain = page(&policy, false);
        assert!(compare(Some(&policy), &plain, false).is_empty());
        assert_eq!(
            compare(Some(&policy), &plain, true),
            [ProbeFinding::Missing(SecurityHeader::StrictTransportSecurity)]
        );
    }

    #[test]
    fn findings_read_as_sentences() {
        let lines: Vec<String> = [
            ProbeFinding::Missing(SecurityHeader::ReferrerPolicy),
            ProbeFinding::Duplicated(SecurityHeader::FrameOptions),
            ProbeFinding::Unexpected(SecurityHeader::PermissionsPolicy),
            ProbeFinding::Different {
                header: SecurityHeader::FrameOptions,
                received: "DENY".to_owned(),
            },
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(
            lines,
            [
                "Referrer-Policy is missing",
                "X-Frame-Options is sent more than once",
                "Permissions-Policy is switched off but still sent",
                "X-Frame-Options is \"DENY\" instead of the configured value",
            ]
        );
    }
}
