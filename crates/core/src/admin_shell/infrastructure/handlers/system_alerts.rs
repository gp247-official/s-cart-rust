//! "System alerts" page (`core::system/SystemAlerts`, S-Cart PHP `SystemAlerts`) and what the dashboard and the header
//! show of it, for administrators only: the texts tell how the site is set up.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-story US-admin-shell-system-alerts-page
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde::Serialize;

use super::auth::STATUS_FLASH;
use crate::admin_shell::application::system_alerts::{alerts, recheck};
use crate::admin_shell::application::translator::{Translator, trans, translator};
use crate::admin_shell::domain::system_alert::{AlertLevel, Finding};
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::system_cli::HealthChecks;

/// Admin path of the page.
pub const SYSTEM_ALERTS_PATH: &str = "system_alerts";
/// How often a minute every check may be run again, by all administrators together.
const RECHECKS: u32 = 6;
/// Critical alerts the dashboard names.
const NAMED: usize = 2;

/// An alert as the page shows it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AlertView {
    key: String,
    level: AlertLevel,
    /// Translated text.
    message: String,
    /// Technical explanation in English; `None` when it is the text already.
    detail: Option<String>,
    items: Vec<String>,
    fix_url: Option<String>,
    fix_label: Option<String>,
}

/// What the dashboard says about the alerts in one line.
#[derive(Debug, Serialize)]
pub struct AlertSummary {
    critical: usize,
    /// To look at, the checks that could not run included.
    warning: usize,
    info: usize,
    ok: usize,
    /// Texts of the first critical alerts.
    named: Vec<String>,
    url: String,
}

/// URL of admin path `path`.
fn admin_url(path: &str) -> String {
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    format!("{prefix}/{path}")
}

/// Text of `finding`: the translation, or the explanation of the check when there is none.
pub(super) fn text_of(finding: &Finding, labels: &Translator) -> String {
    if finding.level == AlertLevel::Unchecked {
        return labels.get("admin.alerts.unchecked", &[("check", &finding.name)]);
    }
    let text = finding.text();
    let params: Vec<(&str, &str)> = text
        .params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let translated = labels.get(&text.key, &params);
    if translated == text.key {
        finding.detail.clone()
    } else {
        translated
    }
}

/// The alerts as the page shows them.
async fn views(findings: Vec<Finding>, labels: &Translator) -> laravel::Result<Vec<AlertView>> {
    let checks = laravel::resolve::<HealthChecks>().await?;
    let views = findings
        .into_iter()
        .map(|finding| {
            let message = text_of(&finding, labels);
            let needs_work = !matches!(finding.level, AlertLevel::Ok | AlertLevel::Unchecked);
            let fix = checks
                .iter()
                .find(|check| check.name() == finding.name)
                .and_then(|check| check.fix())
                .filter(|_| needs_work);
            AlertView {
                detail: Some(finding.detail).filter(|detail| needs_work && *detail != message),
                key: finding.name,
                level: finding.level,
                message,
                items: finding.items,
                fix_url: fix.map(|fix| admin_url(fix.path)),
                fix_label: fix.map(|fix| labels.get(fix.label, &[])),
            }
        })
        .collect();
    Ok(views)
}

/// The page.
///
/// # Errors
///
/// The checks or the translations cannot be resolved.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts-page
pub async fn index() -> laravel::Result<Page> {
    let findings = alerts().await?;
    // WHY the oldest: the page as a whole is no fresher than that.
    let checked_at = findings.iter().map(|finding| finding.checked_at).min();
    let labels = translator().await?;
    Ok(inertia::render(
        "core::system/SystemAlerts",
        props! { "alerts" => views(findings, &labels).await?, "checkedAt" => checked_at },
    ))
}

/// Runs every check again and shows the page; pressed too often, it says so and shows what is known.
///
/// # Errors
///
/// The checks cannot be resolved, or the limit cannot be read.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts-page
pub async fn refresh() -> laravel::Result<Redirect> {
    let limit = Limit::per_minute(RECHECKS);
    if rate_limit::attempt("gp247:alert:recheck", limit).await?.is_err() {
        inertia::flash(STATUS_FLASH, trans("admin.alerts.recheck_later", &[]).await?)?;
        return Ok(Redirect::back());
    }
    recheck().await?;
    Ok(Redirect::back())
}

/// The line of the dashboard.
///
/// # Errors
///
/// The checks or the translations cannot be resolved.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub async fn summary() -> laravel::Result<AlertSummary> {
    let findings = alerts().await?;
    let labels = translator().await?;
    let count = |level| findings.iter().filter(|finding| finding.level == level).count();
    Ok(AlertSummary {
        critical: count(AlertLevel::Critical),
        warning: count(AlertLevel::Warning) + count(AlertLevel::Unchecked),
        info: count(AlertLevel::Info),
        ok: count(AlertLevel::Ok),
        named: findings
            .iter()
            .filter(|finding| finding.level == AlertLevel::Critical)
            .take(NAMED)
            .map(|finding| text_of(finding, &labels))
            .collect(),
        url: admin_url(SYSTEM_ALERTS_PATH),
    })
}
