//! HSTS settings: the `max-age` steps an owner may pick, and the rules that keep a site from locking its visitors out
//! (S-Cart PHP `HstsSetting`).
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-hsts-opt-in
// @aidlc-adr ADR-security-headers-settings-hsts-kill-switch

/// `max-age` steps, shortest first; an owner starts at five minutes and moves up once HTTPS is known to be stable.
///
/// AI-DLC: unit security-headers · story US-security-headers-hsts-opt-in
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MaxAgeStep {
    /// 5 minutes.
    FiveMinutes,
    /// 1 day.
    OneDay,
    /// 1 week.
    OneWeek,
    /// 1 month (30 days).
    OneMonth,
    /// 6 months (180 days).
    SixMonths,
    /// 1 year (365 days).
    OneYear,
    /// 2 years.
    TwoYears,
}

impl MaxAgeStep {
    /// Every step, shortest first.
    pub const ALL: [Self; 7] = [
        Self::FiveMinutes,
        Self::OneDay,
        Self::OneWeek,
        Self::OneMonth,
        Self::SixMonths,
        Self::OneYear,
        Self::TwoYears,
    ];

    /// Length of the step in seconds, the value sent in the header and stored in the settings.
    pub const fn seconds(self) -> u32 {
        match self {
            Self::FiveMinutes => 300,
            Self::OneDay => 86_400,
            Self::OneWeek => 604_800,
            Self::OneMonth => 2_592_000,
            Self::SixMonths => 15_552_000,
            Self::OneYear => 31_536_000,
            Self::TwoYears => 63_072_000,
        }
    }

    /// The step lasting exactly `seconds`, if there is one.
    pub fn from_seconds(seconds: u64) -> Option<Self> {
        Self::ALL.into_iter().find(|step| u64::from(step.seconds()) == seconds)
    }
}

/// Why HSTS settings were refused; each maps to an S-Cart label shown on the settings screen.
///
/// AI-DLC: unit security-headers · story US-security-headers-hsts-opt-in
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidSecuritySetting {
    /// `max-age` is not one of the steps.
    #[error("max-age must be one of the offered steps")]
    UnknownStep,
    /// `preload` without `includeSubDomains` and at least one year.
    #[error("preload needs includeSubDomains and a max-age of at least one year")]
    PreloadNeedsSubdomainsAndYear,
    /// HSTS switched on while the site address is not `https://`.
    #[error("HSTS can only be switched on when the site address uses https://")]
    HstsNeedsHttps,
}

impl InvalidSecuritySetting {
    /// Translation key of the message.
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownStep => "admin.security_headers.error_hsts_step",
            Self::PreloadNeedsSubdomainsAndYear => "admin.security_headers.error_hsts_preload",
            Self::HstsNeedsHttps => "admin.security_headers.error_hsts_needs_https",
        }
    }

    /// Form field the message belongs to.
    pub const fn field(self) -> &'static str {
        match self {
            Self::UnknownStep => "hsts_max_age",
            Self::PreloadNeedsSubdomainsAndYear => "hsts_preload",
            Self::HstsNeedsHttps => "hsts_enabled",
        }
    }
}

/// `Strict-Transport-Security` settings. Built only through [`HstsSetting::new`] (what an owner saves) or
/// [`HstsSetting::from_stored`] (what is read back), so `preload` never goes out without its preconditions.
///
/// AI-DLC: unit security-headers · story US-security-headers-hsts-opt-in
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HstsSetting {
    enabled: bool,
    max_age: MaxAgeStep,
    subdomains: bool,
    preload: bool,
}

impl Default for HstsSetting {
    /// Switched off, five minutes, no option: what a new site starts with.
    fn default() -> Self {
        Self {
            enabled: false,
            max_age: MaxAgeStep::FiveMinutes,
            subdomains: false,
            preload: false,
        }
    }
}

impl HstsSetting {
    /// Settings an owner submits.
    ///
    /// # Errors
    ///
    /// [`InvalidSecuritySetting::UnknownStep`] for a `max-age` outside the steps;
    /// [`InvalidSecuritySetting::PreloadNeedsSubdomainsAndYear`] for `preload` without `includeSubDomains` and one year;
    /// [`InvalidSecuritySetting::HstsNeedsHttps`] for HSTS switched on while the site address is not HTTPS.
    pub fn new(
        enabled: bool,
        max_age_seconds: u64,
        subdomains: bool,
        preload: bool,
        site_is_https: bool,
    ) -> Result<Self, InvalidSecuritySetting> {
        let max_age = MaxAgeStep::from_seconds(max_age_seconds).ok_or(InvalidSecuritySetting::UnknownStep)?;
        if preload && !(subdomains && max_age >= MaxAgeStep::OneYear) {
            return Err(InvalidSecuritySetting::PreloadNeedsSubdomainsAndYear);
        }
        if enabled && !site_is_https {
            return Err(InvalidSecuritySetting::HstsNeedsHttps);
        }
        Ok(Self {
            enabled,
            max_age,
            subdomains,
            preload,
        })
    }

    /// Settings read back from storage, never refused: an unknown `max-age` switches HSTS off, and `preload` is dropped
    /// when its preconditions do not hold. The site address is not checked here (the doctor reports that case).
    pub fn from_stored(enabled: bool, max_age_seconds: u64, subdomains: bool, preload: bool) -> Self {
        let Some(max_age) = MaxAgeStep::from_seconds(max_age_seconds) else {
            return Self::default();
        };
        Self {
            enabled,
            max_age,
            subdomains,
            preload: preload && subdomains && max_age >= MaxAgeStep::OneYear,
        }
    }

    /// Whether HSTS is switched on.
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    /// The `max-age` step.
    pub const fn max_age(&self) -> MaxAgeStep {
        self.max_age
    }

    /// Whether `includeSubDomains` is sent.
    pub const fn subdomains(&self) -> bool {
        self.subdomains
    }

    /// Whether `preload` is sent.
    pub const fn preload(&self) -> bool {
        self.preload
    }

    /// The header value, or `None` while HSTS is switched off.
    pub fn header_value(&self) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let mut value = format!("max-age={}", self.max_age.seconds());
        if self.subdomains {
            value.push_str("; includeSubDomains");
        }
        if self.preload {
            value.push_str("; preload");
        }
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_the_seven_php_values_in_order() {
        let seconds: Vec<u32> = MaxAgeStep::ALL.iter().map(|s| s.seconds()).collect();
        assert_eq!(
            seconds,
            [300, 86_400, 604_800, 2_592_000, 15_552_000, 31_536_000, 63_072_000]
        );
        assert_eq!(MaxAgeStep::from_seconds(31_536_000), Some(MaxAgeStep::OneYear));
        assert_eq!(MaxAgeStep::from_seconds(301), None);
    }

    #[test]
    fn a_new_site_has_hsts_off_at_five_minutes() {
        let hsts = HstsSetting::default();
        assert!(!hsts.enabled() && !hsts.subdomains() && !hsts.preload());
        assert_eq!(hsts.max_age(), MaxAgeStep::FiveMinutes);
        assert_eq!(hsts.header_value(), None);
    }

    #[test]
    fn the_header_lists_the_options_that_are_on() {
        let plain = HstsSetting::new(true, 300, false, false, true).expect("valid");
        assert_eq!(plain.header_value().as_deref(), Some("max-age=300"));
        let full = HstsSetting::new(true, 63_072_000, true, true, true).expect("valid");
        assert_eq!(
            full.header_value().as_deref(),
            Some("max-age=63072000; includeSubDomains; preload")
        );
    }

    #[test]
    fn preload_needs_subdomains_and_one_year() {
        assert_eq!(
            HstsSetting::new(true, 31_536_000, false, true, true),
            Err(InvalidSecuritySetting::PreloadNeedsSubdomainsAndYear)
        );
        assert_eq!(
            HstsSetting::new(true, 15_552_000, true, true, true),
            Err(InvalidSecuritySetting::PreloadNeedsSubdomainsAndYear)
        );
        assert!(HstsSetting::new(true, 31_536_000, true, true, true).is_ok());
    }

    #[test]
    fn hsts_cannot_be_switched_on_without_https_but_may_stay_off() {
        assert_eq!(
            HstsSetting::new(true, 300, false, false, false),
            Err(InvalidSecuritySetting::HstsNeedsHttps)
        );
        assert!(HstsSetting::new(false, 300, true, false, false).is_ok());
    }

    #[test]
    fn an_unknown_step_is_refused_when_saved_and_switches_hsts_off_when_read() {
        assert_eq!(
            HstsSetting::new(false, 42, false, false, true),
            Err(InvalidSecuritySetting::UnknownStep)
        );
        assert_eq!(HstsSetting::from_stored(true, 42, true, true), HstsSetting::default());
    }

    #[test]
    fn a_stored_preload_without_its_preconditions_is_dropped() {
        let hsts = HstsSetting::from_stored(true, 86_400, true, true);
        assert!(hsts.enabled() && hsts.subdomains() && !hsts.preload());
        assert_eq!(hsts.header_value().as_deref(), Some("max-age=86400; includeSubDomains"));
    }

    #[test]
    fn every_refusal_names_its_label_and_field() {
        for (error, key, field) in [
            (InvalidSecuritySetting::UnknownStep, "error_hsts_step", "hsts_max_age"),
            (
                InvalidSecuritySetting::PreloadNeedsSubdomainsAndYear,
                "error_hsts_preload",
                "hsts_preload",
            ),
            (
                InvalidSecuritySetting::HstsNeedsHttps,
                "error_hsts_needs_https",
                "hsts_enabled",
            ),
        ] {
            assert!(error.message_key().ends_with(key));
            assert_eq!(error.field(), field);
            assert!(!error.to_string().is_empty());
        }
    }
}
