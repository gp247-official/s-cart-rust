//! What security headers a response gets: the fixed values, which header suits which kind of response, and the
//! browser features extensions may open (S-Cart PHP `HeaderPolicy`, `ResponseKind`).
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-defaults
// @aidlc-story US-security-headers-hsts-opt-in
// @aidlc-adr ADR-security-headers-global-policy-middleware

use std::collections::BTreeSet;

use super::hsts::HstsSetting;

/// Value of `X-Frame-Options`: only the site's own pages may frame its pages.
pub const FRAME_OPTIONS: &str = "SAMEORIGIN";
/// Value of `X-Content-Type-Options`.
pub const NOSNIFF: &str = "nosniff";
/// Value of `Referrer-Policy`.
pub const REFERRER_POLICY: &str = "strict-origin-when-cross-origin";

/// The headers this unit manages.
///
/// AI-DLC: unit security-headers · story US-security-headers-settings
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SecurityHeader {
    /// `X-Frame-Options`.
    FrameOptions,
    /// `X-Content-Type-Options`.
    ContentTypeOptions,
    /// `Referrer-Policy`.
    ReferrerPolicy,
    /// `Permissions-Policy`.
    PermissionsPolicy,
    /// `Strict-Transport-Security`.
    StrictTransportSecurity,
}

impl SecurityHeader {
    /// Every header, in the order the settings screen lists them.
    pub const ALL: [Self; 5] = [
        Self::FrameOptions,
        Self::ContentTypeOptions,
        Self::ReferrerPolicy,
        Self::PermissionsPolicy,
        Self::StrictTransportSecurity,
    ];

    /// Header name, lower case as HTTP/2 sends it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::FrameOptions => "x-frame-options",
            Self::ContentTypeOptions => "x-content-type-options",
            Self::ReferrerPolicy => "referrer-policy",
            Self::PermissionsPolicy => "permissions-policy",
            Self::StrictTransportSecurity => "strict-transport-security",
        }
    }

    /// Header name as people write it.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::FrameOptions => "X-Frame-Options",
            Self::ContentTypeOptions => "X-Content-Type-Options",
            Self::ReferrerPolicy => "Referrer-Policy",
            Self::PermissionsPolicy => "Permissions-Policy",
            Self::StrictTransportSecurity => "Strict-Transport-Security",
        }
    }
}

/// Browser features the `Permissions-Policy` header turns off unless an extension asks to keep one.
///
/// AI-DLC: unit security-headers · story US-security-headers-defaults
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BrowserFeature {
    /// Camera.
    Camera,
    /// Microphone.
    Microphone,
    /// Location.
    Geolocation,
}

impl BrowserFeature {
    /// Every feature, in header order.
    pub const ALL: [Self; 3] = [Self::Camera, Self::Microphone, Self::Geolocation];

    /// Directive name in `Permissions-Policy`.
    pub const fn directive(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Geolocation => "geolocation",
        }
    }
}

/// What a response is, which decides the headers that make sense on it.
///
/// AI-DLC: unit security-headers · story US-security-headers-defaults
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseKind {
    /// A page, a redirect or an empty answer.
    Html,
    /// JSON (API, Inertia page objects, errors of either).
    Json,
    /// A download or a static file (image, font, stylesheet, script, PDF, XML…).
    File,
}

impl ResponseKind {
    /// Kind of a response from its `Content-Type` and `Content-Disposition`: an attachment is a file; JSON and `+json`
    /// types are JSON; HTML, XHTML and responses without a type (redirects, 204) are pages; anything else is a file.
    pub fn of(content_type: Option<&str>, disposition: Option<&str>) -> Self {
        if disposition.is_some_and(|d| d.trim_start().to_ascii_lowercase().starts_with("attachment")) {
            return Self::File;
        }
        let Some(content_type) = content_type else {
            return Self::Html;
        };
        let media = content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if media.is_empty() || media == "text/html" || media == "application/xhtml+xml" {
            Self::Html
        } else if media == "application/json" || media.ends_with("+json") {
            Self::Json
        } else {
            Self::File
        }
    }
}

/// The site-wide security header policy: one switch per header, the HSTS settings and the browser features extensions
/// opened. Header values are fixed; nothing here is a free-form string.
///
/// AI-DLC: unit security-headers · story US-security-headers-defaults
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderPolicy {
    frame: bool,
    nosniff: bool,
    referrer: bool,
    permissions: bool,
    hsts: HstsSetting,
    granted: BTreeSet<BrowserFeature>,
}

impl Default for HeaderPolicy {
    /// The conservative policy.
    fn default() -> Self {
        Self::conservative()
    }
}

impl HeaderPolicy {
    /// Four headers on, HSTS off, no feature opened: what a new site sends, and what is sent whenever the saved settings
    /// cannot be read.
    pub fn conservative() -> Self {
        Self {
            frame: true,
            nosniff: true,
            referrer: true,
            permissions: true,
            hsts: HstsSetting::default(),
            granted: BTreeSet::new(),
        }
    }

    /// Policy with each header switched as given, and the HSTS settings.
    pub fn new(frame: bool, nosniff: bool, referrer: bool, permissions: bool, hsts: HstsSetting) -> Self {
        Self {
            frame,
            nosniff,
            referrer,
            permissions,
            hsts,
            granted: BTreeSet::new(),
        }
    }

    /// The same policy keeping `features` usable (it only ever opens features, never closes more).
    #[must_use]
    pub fn granting(mut self, features: impl IntoIterator<Item = BrowserFeature>) -> Self {
        self.granted.extend(features);
        self
    }

    /// Whether `header` is switched on (HSTS: whether it is enabled at all).
    pub fn is_on(&self, header: SecurityHeader) -> bool {
        match header {
            SecurityHeader::FrameOptions => self.frame,
            SecurityHeader::ContentTypeOptions => self.nosniff,
            SecurityHeader::ReferrerPolicy => self.referrer,
            SecurityHeader::PermissionsPolicy => self.permissions,
            SecurityHeader::StrictTransportSecurity => self.hsts.enabled(),
        }
    }

    /// The HSTS settings.
    pub const fn hsts(&self) -> &HstsSetting {
        &self.hsts
    }

    /// Features extensions opened.
    pub fn granted(&self) -> impl Iterator<Item = BrowserFeature> + '_ {
        self.granted.iter().copied()
    }

    /// The four headers that are switched off (HSTS is opt-in and not listed).
    pub fn switched_off(&self) -> Vec<SecurityHeader> {
        SecurityHeader::ALL
            .into_iter()
            .filter(|h| *h != SecurityHeader::StrictTransportSecurity && !self.is_on(*h))
            .collect()
    }

    /// The `Permissions-Policy` value: every feature off (`()`) except those opened for the site's own pages (`(self)`).
    pub fn permissions_value(&self) -> String {
        BrowserFeature::ALL
            .iter()
            .map(|feature| {
                let allow = if self.granted.contains(feature) { "(self)" } else { "()" };
                format!("{}={allow}", feature.directive())
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Value `header` has under this policy on a response of `kind`, or `None` when it is not sent there. HSTS only goes
    /// out on a request that arrived over HTTPS (`secure`).
    pub fn value_for(&self, header: SecurityHeader, kind: ResponseKind, secure: bool) -> Option<String> {
        if !self.is_on(header) {
            return None;
        }
        match header {
            SecurityHeader::ContentTypeOptions => Some(NOSNIFF.to_owned()),
            SecurityHeader::FrameOptions => (kind == ResponseKind::Html).then(|| FRAME_OPTIONS.to_owned()),
            SecurityHeader::ReferrerPolicy => (kind != ResponseKind::File).then(|| REFERRER_POLICY.to_owned()),
            SecurityHeader::PermissionsPolicy => (kind == ResponseKind::Html).then(|| self.permissions_value()),
            SecurityHeader::StrictTransportSecurity => secure.then(|| self.hsts.header_value()).flatten(),
        }
    }

    /// Every header a response of `kind` gets, with its value.
    pub fn headers_for(&self, kind: ResponseKind, secure: bool) -> Vec<(SecurityHeader, String)> {
        SecurityHeader::ALL
            .into_iter()
            .filter_map(|header| self.value_for(header, kind, secure).map(|value| (header, value)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(headers: &[(SecurityHeader, String)]) -> Vec<&'static str> {
        headers.iter().map(|(h, _)| h.name()).collect()
    }

    fn hsts_on() -> HstsSetting {
        HstsSetting::new(true, 31_536_000, true, false, true).expect("valid")
    }

    #[test]
    fn a_page_gets_the_four_default_headers() {
        let headers = HeaderPolicy::conservative().headers_for(ResponseKind::Html, false);
        assert_eq!(
            headers,
            vec![
                (SecurityHeader::FrameOptions, "SAMEORIGIN".to_owned()),
                (SecurityHeader::ContentTypeOptions, "nosniff".to_owned()),
                (
                    SecurityHeader::ReferrerPolicy,
                    "strict-origin-when-cross-origin".to_owned()
                ),
                (
                    SecurityHeader::PermissionsPolicy,
                    "camera=(), microphone=(), geolocation=()".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn json_gets_only_nosniff_and_referrer_and_files_only_nosniff() {
        let policy = HeaderPolicy::conservative();
        assert_eq!(
            names(&policy.headers_for(ResponseKind::Json, false)),
            ["x-content-type-options", "referrer-policy"]
        );
        assert_eq!(
            names(&policy.headers_for(ResponseKind::File, false)),
            ["x-content-type-options"]
        );
    }

    #[test]
    fn hsts_goes_on_every_kind_but_only_over_https() {
        let policy = HeaderPolicy::new(true, true, true, true, hsts_on());
        for kind in [ResponseKind::Html, ResponseKind::Json, ResponseKind::File] {
            assert!(
                policy
                    .value_for(SecurityHeader::StrictTransportSecurity, kind, true)
                    .is_some()
            );
            assert!(
                policy
                    .value_for(SecurityHeader::StrictTransportSecurity, kind, false)
                    .is_none()
            );
        }
        assert!(
            HeaderPolicy::conservative()
                .value_for(SecurityHeader::StrictTransportSecurity, ResponseKind::Html, true)
                .is_none()
        );
    }

    #[test]
    fn a_switched_off_header_is_not_sent_and_is_listed() {
        let policy = HeaderPolicy::new(false, true, false, true, HstsSetting::default());
        assert_eq!(
            names(&policy.headers_for(ResponseKind::Html, false)),
            ["x-content-type-options", "permissions-policy"]
        );
        assert_eq!(
            policy.switched_off(),
            [SecurityHeader::FrameOptions, SecurityHeader::ReferrerPolicy]
        );
        assert!(HeaderPolicy::conservative().switched_off().is_empty());
    }

    #[test]
    fn an_opened_feature_is_allowed_for_the_site_itself() {
        let policy = HeaderPolicy::conservative().granting([BrowserFeature::Geolocation, BrowserFeature::Geolocation]);
        assert_eq!(
            policy.permissions_value(),
            "camera=(), microphone=(), geolocation=(self)"
        );
        assert_eq!(policy.granted().collect::<Vec<_>>(), [BrowserFeature::Geolocation]);
    }

    #[test]
    fn the_kind_comes_from_the_content_type_and_disposition() {
        assert_eq!(ResponseKind::of(None, None), ResponseKind::Html);
        assert_eq!(
            ResponseKind::of(Some("text/html; charset=utf-8"), None),
            ResponseKind::Html
        );
        assert_eq!(ResponseKind::of(Some(""), None), ResponseKind::Html);
        assert_eq!(
            ResponseKind::of(Some("application/xhtml+xml"), None),
            ResponseKind::Html
        );
        assert_eq!(ResponseKind::of(Some("Application/JSON"), None), ResponseKind::Json);
        assert_eq!(
            ResponseKind::of(Some("application/problem+json"), None),
            ResponseKind::Json
        );
        assert_eq!(ResponseKind::of(Some("image/png"), None), ResponseKind::File);
        assert_eq!(ResponseKind::of(Some("text/css"), None), ResponseKind::File);
        assert_eq!(
            ResponseKind::of(Some("text/html"), Some("Attachment; filename=a.html")),
            ResponseKind::File
        );
        assert_eq!(ResponseKind::of(Some("text/html"), Some("inline")), ResponseKind::Html);
    }

    #[test]
    fn header_names_are_lower_case_and_display_names_are_not() {
        for header in SecurityHeader::ALL {
            assert_eq!(header.name(), header.display_name().to_ascii_lowercase());
        }
        assert_eq!(HeaderPolicy::default(), HeaderPolicy::conservative());
    }
}
