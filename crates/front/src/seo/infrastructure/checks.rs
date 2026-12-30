//! Health check `seo_audit` (ADR-seo-audit-and-health): reads the root store's last SEO check — it never runs one —
//! for `gp247:doctor` and the admin alert block: something to fix is a warning, no result yet is information.
// @aidlc-unit seo
// @aidlc-story US-SEO-health-alert
// @aidlc-adr ADR-seo-audit-and-health

use gp247_core::kernel::StoreId;
use gp247_core::system_cli::application::health_checks::{CheckFuture, HealthCheck};
use gp247_core::system_cli::domain::health::AlertFix;
use gp247_core::system_cli::domain::health::{HealthLevel, HealthReport};

use crate::seo::application::audit::latest;
use crate::seo::domain::audit::AuditRun;

/// The SEO health check.
///
/// AI-DLC: unit seo · story US-SEO-health-alert
pub struct SeoAuditCheck;

/// The report for the last run (or none).
///
/// AI-DLC: unit seo · story US-SEO-health-alert
pub fn report(result: Option<&AuditRun>) -> HealthReport {
    let Some(run) = result else {
        return HealthReport::new(
            HealthLevel::Info,
            "not checked yet; open the SEO check screen and run it",
        )
        .with_notice("admin.alerts.seo_audit_never", &[]);
    };
    let to_fix: Vec<String> = run
        .to_fix()
        .map(|finding| format!("{}: {}", finding.code.as_str(), finding.count))
        .collect();
    if to_fix.is_empty() {
        HealthReport::new(HealthLevel::Ok, format!("checked {}", run.checked_at))
    } else {
        HealthReport::new(HealthLevel::Warning, format!("{} problem type(s) to fix", to_fix.len())).with_items(to_fix)
    }
}

impl HealthCheck for SeoAuditCheck {
    fn name(&self) -> &'static str {
        "seo_audit"
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "seo_audit",
            label: "admin.menu_titles.seo_audit",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        // WHY not the store of the request: the finding is kept for the whole site.
        Box::pin(async { Ok(report(latest(&StoreId::root()).await.as_ref())) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seo::domain::audit::{Code, Finding};

    fn run(codes: &[Code]) -> AuditRun {
        AuditRun {
            store_id: "1".into(),
            checked_at: "2026-12-10T10:00:00".into(),
            complete: true,
            findings: codes
                .iter()
                .map(|code| Finding {
                    code: *code,
                    level: code.level(),
                    count: 2,
                    examples: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn only_findings_to_fix_raise_a_warning() {
        assert_eq!(report(None).level, HealthLevel::Info);
        assert_eq!(report(Some(&run(&[Code::MissingDescription]))).level, HealthLevel::Ok);
        let warning = report(Some(&run(&[Code::ContentNoindex, Code::DuplicateTitle])));
        assert_eq!(warning.level, HealthLevel::Warning);
        assert_eq!(warning.items, ["content_noindex: 2"]);
    }
}
