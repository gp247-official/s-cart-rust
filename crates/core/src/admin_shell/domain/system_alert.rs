//! System alerts of the admin area (S-Cart PHP `AdminAlertService`): the state a health check was last found in, the
//! order alerts are read in, and the rules of the checks the core adds for a site's owner.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-story US-admin-shell-login-failure-alert
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::system_cli::domain::health::{HealthLevel, HealthReport, Notice};

/// Shortest administrator password that raises no alert.
pub const RECOMMENDED_PASSWORD_LENGTH: u16 = 12;
/// Failed administrator sign-ins in a day that call for attention.
pub const FAILURES_WARNING: u64 = 10;
/// Failed administrator sign-ins in a day that mean an attack.
pub const FAILURES_CRITICAL: u64 = 50;
/// Addresses trying the names of real administrators in a day that mean an attack.
pub const ADDRESSES_CRITICAL: u64 = 5;
/// Failed sign-ins of other accounts in a day worth knowing.
pub const OTHER_FAILURES_INFO: u64 = 100;

/// How an alert is read, most urgent first.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertLevel {
    /// Must be fixed.
    Critical,
    /// Should be looked at.
    Warning,
    /// Worth knowing.
    Info,
    /// The check failed or took too long: nobody knows, so it never counts as passed.
    Unchecked,
    /// Nothing to do.
    Ok,
}

impl From<HealthLevel> for AlertLevel {
    /// The level a check reported.
    fn from(level: HealthLevel) -> Self {
        match level {
            HealthLevel::Critical => Self::Critical,
            HealthLevel::Warning => Self::Warning,
            HealthLevel::Info => Self::Info,
            HealthLevel::Ok => Self::Ok,
        }
    }
}

/// What a check was last found to be, as kept in the cache.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Name of the check.
    pub name: String,
    /// Level.
    pub level: AlertLevel,
    /// Explanation in English, as the doctor prints it.
    pub detail: String,
    /// Offending items.
    pub items: Vec<String>,
    /// Text the check brings itself.
    pub notice: Option<Notice>,
    /// When the check ran, in seconds since 1970.
    pub checked_at: i64,
}

impl Finding {
    /// The finding of check `name`, from its report or from the fact that it did not give one.
    pub fn new(name: &str, report: Option<HealthReport>, checked_at: i64) -> Self {
        let name = name.to_string();
        match report {
            Some(report) => Self {
                name,
                level: report.level.into(),
                detail: report.detail,
                items: report.items,
                notice: report.notice,
                checked_at,
            },
            None => Self {
                name,
                level: AlertLevel::Unchecked,
                detail: String::new(),
                items: Vec::new(),
                notice: None,
                checked_at,
            },
        }
    }

    /// The text to translate: the check's own, else the one named after the check.
    pub fn text(&self) -> Notice {
        if let Some(notice) = &self.notice {
            return notice.clone();
        }
        let ending = if self.level == AlertLevel::Ok { "_ok" } else { "" };
        Notice {
            key: format!("admin.alerts.{}{ending}", self.name),
            params: vec![("count".to_string(), self.items.len().to_string())],
        }
    }
}

/// `findings` most urgent first; those of one level keep the order the checks were registered in.
pub fn by_urgency(mut findings: Vec<Finding>) -> Vec<Finding> {
    findings.sort_by_key(|finding| finding.level);
    findings
}

/// Judges how the site is reached: `address` is `APP_URL`, `secure_cookie` whether the session cookie only travels over
/// HTTPS.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub fn assess_https(address: &str, secure_cookie: bool, production: bool) -> HealthReport {
    let https = address.trim().to_ascii_lowercase().starts_with("https://");
    if https && secure_cookie {
        return HealthReport::new(HealthLevel::Ok, "APP_URL is https:// and the session cookie is secure");
    }
    let level = if production {
        HealthLevel::Critical
    } else {
        HealthLevel::Info
    };
    let detail = if https {
        "the session cookie also travels over HTTP; remove SESSION_SECURE_COOKIE=false"
    } else {
        "APP_URL is not https://; serve the site over HTTPS and correct APP_URL"
    };
    HealthReport::new(level, detail)
}

/// What the headers of a request tell about the proxies it came through.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProxyTraces {
    /// `X-Forwarded-For` is there. The framework removes it unless the request came from a declared proxy.
    pub forwarded: bool,
    /// The visitor's address as a CDN tells it (`CF-Connecting-IP`, `True-Client-IP`).
    pub cdn_visitor: Option<IpAddr>,
    /// `X-Real-IP` is there.
    pub real_ip: bool,
    /// `Via` is there.
    pub via: bool,
}

/// Whether a request of an administrator, which seems to come from `client`, came through a reverse proxy the site was
/// not told about.
///
/// A CDN that names another visitor than `client` was not declared, even when the proxy behind it was. Without a
/// declared proxy the other traces count. `Via` alone does so only from inside the site's own network, as does no trace
/// at all on a live site: a company's web filter on the administrator's side adds `Via` too, and must not be trusted.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub fn through_undeclared_proxy(client: IpAddr, traces: ProxyTraces, production: bool) -> bool {
    let another_visitor = traces
        .cdn_visitor
        .is_some_and(|visitor| visitor.to_canonical() != client.to_canonical());
    another_visitor || (!traces.forwarded && (traces.real_ip || ((traces.via || production) && is_internal(client))))
}

/// Whether `address` belongs to the machine itself or to a private network.
fn is_internal(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

/// Judges the declared proxies from the address of an undeclared one administrators came through lately.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub fn assess_proxies(undeclared: Option<&str>) -> HealthReport {
    match undeclared {
        Some(proxy) => HealthReport::new(
            HealthLevel::Warning,
            "administrators come through a reverse proxy missing from GP247_TRUSTED_PROXIES, so every visitor seems to \
             have its address",
        )
        .with_notice("admin.alerts.undeclared_proxy", &[])
        .with_items(vec![proxy.to_string()]),
        None => HealthReport::new(HealthLevel::Ok, "no undeclared reverse proxy was seen"),
    }
}

/// Judges the shortest password administrators may choose.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub fn assess_password_length(min: u16) -> HealthReport {
    if min >= RECOMMENDED_PASSWORD_LENGTH {
        return HealthReport::new(
            HealthLevel::Ok,
            format!("administrators' passwords have {min} characters or more"),
        );
    }
    HealthReport::new(
        HealthLevel::Warning,
        format!(
            "administrators may choose passwords of {min} characters; ask for {RECOMMENDED_PASSWORD_LENGTH} or more"
        ),
    )
    .with_notice("admin.alerts.password_policy", &[("min", min.to_string())])
}

/// Judges how many stored secrets no longer decrypt.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub fn assess_secrets(unreadable: Vec<String>) -> HealthReport {
    if unreadable.is_empty() {
        return HealthReport::new(HealthLevel::Ok, "stored secrets decrypt");
    }
    HealthReport::new(
        HealthLevel::Critical,
        "stored secrets do not decrypt with GP247_SECRET_KEY; put the former key back or type them again",
    )
    .with_items(unreadable)
}

/// Sign-ins that failed in the last 24 hours.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-alert
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignInFailures {
    /// Whether those of administrators are recorded at all.
    pub recorded: bool,
    /// Of administrators: wrong credentials and blocks.
    pub administrators: u64,
    /// Of administrators: blocks for too many attempts.
    pub blocked: u64,
    /// Addresses they came from.
    pub addresses: u64,
    /// Addresses that tried the name of an existing administrator.
    pub addresses_on_accounts: u64,
    /// Of every other group.
    pub others: u64,
    /// Whether a failure could not be recorded.
    pub missed: bool,
    /// Most frequent addresses and names of the administrators' failures.
    pub top: Vec<String>,
}

/// Judges the failed sign-ins of a day: the first rule that applies decides (S-Cart PHP `LoginFailuresCheck`).
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-alert
pub fn assess_sign_ins(failures: &SignInFailures) -> HealthReport {
    let count = ("count", failures.administrators.to_string());
    if !failures.recorded {
        return HealthReport::new(HealthLevel::Warning, "failed administrator sign-ins are not recorded")
            .with_notice("admin.alerts.login_failures_not_recorded", &[]);
    }
    if failures.administrators >= FAILURES_CRITICAL || failures.addresses_on_accounts >= ADDRESSES_CRITICAL {
        return HealthReport::new(HealthLevel::Critical, "administrator passwords are being guessed")
            .with_notice(
                "admin.alerts.login_failures_critical",
                &[count, ("ips", failures.addresses.to_string())],
            )
            .with_items(failures.top.clone());
    }
    if failures.administrators >= FAILURES_WARNING || failures.blocked > 0 {
        return HealthReport::new(
            HealthLevel::Warning,
            "many failed administrator sign-ins in the last 24 hours",
        )
        .with_notice("admin.alerts.login_failures_warning", &[count])
        .with_items(failures.top.clone());
    }
    if failures.missed {
        return HealthReport::new(
            HealthLevel::Warning,
            "failed sign-ins could not be recorded; read the log",
        )
        .with_notice("admin.alerts.login_failures_write_error", &[]);
    }
    if failures.others >= OTHER_FAILURES_INFO {
        return HealthReport::new(
            HealthLevel::Info,
            "many failed sign-ins of customers in the last 24 hours",
        )
        .with_notice(
            "admin.alerts.login_failures_info",
            &[("count", failures.others.to_string())],
        );
    }
    HealthReport::new(HealthLevel::Ok, "no sign of password guessing in the last 24 hours")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A finding of check `name` at `level`.
    fn finding(name: &str, level: HealthLevel) -> Finding {
        Finding::new(
            name,
            Some(HealthReport::new(level, "detail").with_items(vec!["a".into(), "b".into()])),
            7,
        )
    }

    #[test]
    fn alerts_are_read_most_urgent_first_and_otherwise_as_registered() {
        let findings = vec![
            finding("a", HealthLevel::Ok),
            Finding::new("b", None, 0),
            finding("c", HealthLevel::Warning),
            finding("d", HealthLevel::Critical),
            finding("e", HealthLevel::Info),
            finding("f", HealthLevel::Warning),
        ];
        let names: Vec<_> = by_urgency(findings).into_iter().map(|finding| finding.name).collect();
        assert_eq!(names, ["d", "c", "f", "e", "b", "a"]);
    }

    #[test]
    fn the_text_is_the_checks_own_or_the_one_named_after_it() {
        let count = vec![("count".to_string(), "2".to_string())];
        let text = |finding: Finding| {
            let text = finding.text();
            (text.key, text.params)
        };
        assert_eq!(
            text(finding("mail", HealthLevel::Warning)),
            ("admin.alerts.mail".to_string(), count.clone())
        );
        assert_eq!(
            text(finding("mail", HealthLevel::Ok)),
            ("admin.alerts.mail_ok".to_string(), count)
        );
        let own = HealthReport::new(HealthLevel::Info, "x").with_notice("k", &[("n", "1".into())]);
        assert_eq!(
            text(Finding::new("mail", Some(own), 0)),
            ("k".to_string(), vec![("n".to_string(), "1".to_string())])
        );
    }

    #[test]
    fn a_live_site_must_run_on_https_with_a_secure_cookie() {
        let level = |address, secure, production| assess_https(address, secure, production).level;
        assert_eq!(level(" HTTPS://shop.example", true, true), HealthLevel::Ok);
        assert_eq!(level("http://shop.example", true, true), HealthLevel::Critical);
        assert_eq!(level("https://shop.example", false, true), HealthLevel::Critical);
        assert_eq!(level("http://localhost", false, false), HealthLevel::Info);
    }

    #[test]
    fn an_undeclared_proxy_is_told_from_its_traces_or_an_inner_address() {
        let none = ProxyTraces::default();
        let forwarded = ProxyTraces {
            forwarded: true,
            ..none
        };
        let through =
            |address: &str, traces, production| through_undeclared_proxy(address.parse().unwrap(), traces, production);
        for inner in [
            "127.0.0.1",
            "10.0.0.2",
            "172.18.0.1",
            "192.168.1.9",
            "::1",
            "fd00::1",
            "::ffff:10.0.0.2",
        ] {
            assert!(through(inner, none, true), "{inner}");
            assert!(!through(inner, none, false), "{inner} on a developer's machine");
            assert!(through(inner, ProxyTraces { via: true, ..none }, false), "{inner}");
            assert!(
                !through(inner, ProxyTraces { via: true, ..forwarded }, true),
                "{inner} behind a declared proxy"
            );
        }
        let visitor = "203.0.113.7";
        assert!(!through(visitor, none, true), "a visitor without any proxy");
        assert!(
            !through(visitor, ProxyTraces { via: true, ..none }, true),
            "the web filter of the administrator's office"
        );
        let real_ip = |traces| ProxyTraces {
            real_ip: true,
            ..traces
        };
        assert!(through(visitor, real_ip(none), false), "a proxy on another server");
        assert!(!through(visitor, real_ip(forwarded), true));
    }

    #[test]
    fn a_cdn_in_front_of_a_declared_proxy_is_told_too() {
        let through = |visitor: &str, forwarded| {
            let traces = ProxyTraces {
                forwarded,
                cdn_visitor: Some(visitor.parse().unwrap()),
                ..ProxyTraces::default()
            };
            through_undeclared_proxy("198.51.100.4".parse().unwrap(), traces, true)
        };
        assert!(through("203.0.113.7", false), "only the CDN");
        assert!(through("203.0.113.7", true), "the CDN before a declared proxy");
        assert!(!through("198.51.100.4", true), "both declared");
        assert!(!through("::ffff:198.51.100.4", true), "both declared");
    }

    #[test]
    fn short_administrator_passwords_are_pointed_out() {
        assert_eq!(assess_password_length(12).level, HealthLevel::Ok);
        let report = assess_password_length(11);
        assert_eq!(report.level, HealthLevel::Warning);
        assert_eq!(report.notice.unwrap().params, [("min".to_string(), "11".to_string())]);
    }

    #[test]
    fn a_secret_that_no_longer_decrypts_is_critical() {
        assert_eq!(assess_secrets(Vec::new()).level, HealthLevel::Ok);
        assert_eq!(
            assess_secrets(vec!["smtp_password".into()]).level,
            HealthLevel::Critical
        );
    }

    #[test]
    fn failed_sign_ins_follow_the_thresholds() {
        let calm = SignInFailures {
            recorded: true,
            ..SignInFailures::default()
        };
        let judged = |change: fn(&mut SignInFailures)| {
            let mut failures = calm.clone();
            change(&mut failures);
            let report = assess_sign_ins(&failures);
            (
                report.level,
                report
                    .notice
                    .map(|n| n.key.replace("admin.alerts.login_failures_", ""))
                    .unwrap_or_default(),
            )
        };
        let is = |level, key: &str| (level, key.to_string());
        assert_eq!(judged(|_| ()), is(HealthLevel::Ok, ""));
        assert_eq!(judged(|f| f.recorded = false), is(HealthLevel::Warning, "not_recorded"));
        assert_eq!(judged(|f| f.administrators = 9), is(HealthLevel::Ok, ""));
        assert_eq!(judged(|f| f.administrators = 10), is(HealthLevel::Warning, "warning"));
        assert_eq!(judged(|f| f.administrators = 49), is(HealthLevel::Warning, "warning"));
        assert_eq!(judged(|f| f.administrators = 50), is(HealthLevel::Critical, "critical"));
        assert_eq!(judged(|f| f.addresses_on_accounts = 4), is(HealthLevel::Ok, ""));
        assert_eq!(
            judged(|f| f.addresses_on_accounts = 5),
            is(HealthLevel::Critical, "critical")
        );
        assert_eq!(judged(|f| f.blocked = 1), is(HealthLevel::Warning, "warning"));
        assert_eq!(judged(|f| f.missed = true), is(HealthLevel::Warning, "write_error"));
        assert_eq!(judged(|f| f.others = 99), is(HealthLevel::Ok, ""));
        assert_eq!(judged(|f| f.others = 100), is(HealthLevel::Info, "info"));
    }
}
