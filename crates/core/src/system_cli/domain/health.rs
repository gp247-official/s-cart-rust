//! Health check results and the `gp247:doctor` report built from them (rules of S-Cart PHP `gp247:doctor`).
// @aidlc-unit system-cli
// @aidlc-story US-CLI-004
// @aidlc-story US-CLI-doctor-registered-checks
// @aidlc-adr ADR-system-cli-health-check-registry

use serde::{Deserialize, Serialize};

/// Severity a registered check reports, to the doctor and to the alerts of the admin area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HealthLevel {
    /// Nothing to do.
    Ok,
    /// Worth knowing, nothing to fix.
    Info,
    /// Should be fixed.
    Warning,
    /// Must be fixed before going live.
    Critical,
}

/// Result of one health check.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-registered-checks
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthReport {
    /// Severity.
    pub level: HealthLevel,
    /// One-line explanation (English, for the CLI).
    pub detail: String,
    /// Optional list of offending items (files, settings…).
    pub items: Vec<String>,
    /// Text of the admin area when the usual one (`admin.alerts.<check>`) does not say enough.
    pub notice: Option<Notice>,
}

/// A translated text: its key and the values of its placeholders.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-alert-check-registry
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    /// Translation key.
    pub key: String,
    /// Placeholder names and values; never a secret.
    pub params: Vec<(String, String)>,
}

/// Where an administrator fixes what a check found.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-alert-check-registry
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlertFix {
    /// Admin path of the screen, below the prefix.
    pub path: &'static str,
    /// Translation key of the link.
    pub label: &'static str,
}

impl HealthReport {
    /// Report of `level` with `detail` and no items.
    pub fn new(level: HealthLevel, detail: impl Into<String>) -> Self {
        Self {
            level,
            detail: detail.into(),
            items: Vec::new(),
            notice: None,
        }
    }

    /// The same report, shown in the admin area with the text `key` and its `params`.
    #[must_use]
    pub fn with_notice(self, key: impl Into<String>, params: &[(&str, String)]) -> Self {
        let params = params
            .iter()
            .map(|(name, value)| ((*name).to_string(), value.clone()))
            .collect();
        Self {
            notice: Some(Notice {
                key: key.into(),
                params,
            }),
            ..self
        }
    }

    /// The same report listing `items`.
    #[must_use]
    pub fn with_items(self, items: Vec<String>) -> Self {
        Self { items, ..self }
    }
}

/// Status of a doctor line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DoctorStatus {
    /// Fine (or skipped).
    Pass,
    /// Needs attention; does not change the exit status.
    Warn,
    /// Blocks the site; only environment checks produce it.
    Fail,
}

impl DoctorStatus {
    /// Doctor status of a registered check's level: critical and warning warn, info and ok pass.
    pub const fn from_level(level: HealthLevel) -> Self {
        match level {
            HealthLevel::Critical | HealthLevel::Warning => Self::Warn,
            HealthLevel::Info | HealthLevel::Ok => Self::Pass,
        }
    }

    /// Lower-case label, as printed.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Warn => "warn",
            Self::Fail => "fail",
        }
    }
}

/// One line of the doctor report (`data.checks[]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DoctorRow {
    /// Check name (snake_case, unique in a report).
    pub name: String,
    /// Status.
    pub status: DoctorStatus,
    /// Explanation.
    pub detail: String,
    /// Offending items.
    pub items: Vec<String>,
}

impl DoctorRow {
    /// Line of check `name`.
    pub fn new(name: &str, status: DoctorStatus, detail: impl Into<String>) -> Self {
        Self {
            name: name.to_string(),
            status,
            detail: detail.into(),
            items: Vec::new(),
        }
    }

    /// Line of a registered check that reported `report`.
    pub fn from_report(name: &str, report: HealthReport) -> Self {
        Self {
            name: name.to_string(),
            status: DoctorStatus::from_level(report.level),
            detail: report.detail,
            items: report.items,
        }
    }

    /// Line of a registered check that did not run: `pass` with `skipped (<reason>)`.
    pub fn skipped(name: &str, reason: &str) -> Self {
        Self::new(name, DoctorStatus::Pass, format!("skipped ({reason})"))
    }
}

/// Count of lines per status (`data.summary`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct DoctorSummary {
    /// Lines that pass.
    pub pass: usize,
    /// Lines that warn.
    pub warn: usize,
    /// Lines that fail.
    pub fail: usize,
}

/// The doctor report: environment lines first, then registered checks, one line per name.
///
/// AI-DLC: unit system-cli · story US-CLI-004
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DoctorReport {
    rows: Vec<DoctorRow>,
}

impl DoctorReport {
    /// Whether a line named `name` is already in the report.
    pub fn has(&self, name: &str) -> bool {
        self.rows.iter().any(|row| row.name == name)
    }

    /// Adds `row` unless a line with the same name is already there; returns whether it was added.
    pub fn push(&mut self, row: DoctorRow) -> bool {
        if self.has(&row.name) {
            return false;
        }
        self.rows.push(row);
        true
    }

    /// Lines in order.
    pub fn rows(&self) -> &[DoctorRow] {
        &self.rows
    }

    /// Count per status.
    pub fn summary(&self) -> DoctorSummary {
        self.rows.iter().fold(DoctorSummary::default(), |mut sum, row| {
            match row.status {
                DoctorStatus::Pass => sum.pass += 1,
                DoctorStatus::Warn => sum.warn += 1,
                DoctorStatus::Fail => sum.fail += 1,
            }
            sum
        })
    }

    /// Whether any line fails: the doctor then exits with `checks_failed` (status 1), as in PHP.
    pub fn failed(&self) -> bool {
        self.rows.iter().any(|row| row.status == DoctorStatus::Fail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_map_to_doctor_statuses_as_in_php() {
        assert_eq!(DoctorStatus::from_level(HealthLevel::Critical), DoctorStatus::Warn);
        assert_eq!(DoctorStatus::from_level(HealthLevel::Warning), DoctorStatus::Warn);
        assert_eq!(DoctorStatus::from_level(HealthLevel::Info), DoctorStatus::Pass);
        assert_eq!(DoctorStatus::from_level(HealthLevel::Ok), DoctorStatus::Pass);
    }

    #[test]
    fn a_line_with_an_existing_name_is_not_added_twice() {
        let mut report = DoctorReport::default();
        assert!(report.push(DoctorRow::new("database", DoctorStatus::Pass, "ok")));
        assert!(!report.push(DoctorRow::from_report(
            "database",
            HealthReport::new(HealthLevel::Critical, "again")
        )));
        assert_eq!(report.rows().len(), 1);
        assert_eq!(report.rows()[0].detail, "ok");
    }

    #[test]
    fn only_a_failing_line_fails_the_report() {
        let mut report = DoctorReport::default();
        report.push(DoctorRow::from_report(
            "cache_store",
            HealthReport::new(HealthLevel::Critical, "x").with_items(vec!["a".into()]),
        ));
        report.push(DoctorRow::skipped("app_debug", "check failed"));
        assert!(!report.failed());
        assert_eq!(
            report.summary(),
            DoctorSummary {
                pass: 1,
                warn: 1,
                fail: 0
            }
        );
        assert_eq!(report.rows()[0].items, vec!["a".to_string()]);
        assert_eq!(report.rows()[1].detail, "skipped (check failed)");
        report.push(DoctorRow::new("database", DoctorStatus::Fail, "down"));
        assert!(report.failed());
        assert_eq!(report.summary().fail, 1);
    }

    #[test]
    fn statuses_print_in_lower_case() {
        assert_eq!(DoctorStatus::Warn.label(), "warn");
        assert_eq!(
            serde_json::to_value(DoctorStatus::Fail).unwrap(),
            serde_json::json!("fail")
        );
    }
}
