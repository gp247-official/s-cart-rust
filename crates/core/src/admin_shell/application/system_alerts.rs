//! System alerts: runs the health checks of every crate side by side and keeps what they found for a while. The page and
//! the scheduled refresh run checks; the number in the header only reads what is kept.
//!
//! A check runs in a task of its own, one run at a time on the whole site: whoever waits for it gives up after
//! [`CHECK_TIMEOUT`], while the check finishes and tidies up behind itself.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-story US-admin-shell-system-alerts-page
// @aidlc-story US-admin-shell-alert-check-registry
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use std::sync::Arc;
use std::time::Duration;

use laravel::cache;
use laravel::event::Event;
use laravel::task;

use crate::admin_shell::domain::system_alert::{AlertLevel, Finding, by_urgency};
use crate::system_cli::application::health_checks::{HealthCheck, HealthChecks};
use crate::system_cli::application::precondition::{InstallProbe, Precondition};
use crate::system_cli::domain::health::Notice;

/// Longest anybody waits for a check.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(5);
/// Time between two scheduled refreshes.
pub const REFRESH_EVERY: Duration = Duration::from_secs(300);
/// Longest a check runs before it is broken off.
const RUN_LIMIT: Duration = Duration::from_secs(60);
/// Checks running at the same time.
const AT_ONCE: usize = 6;
/// Shortest a finding is kept, so a page load never finds the cache just emptied.
const MIN_CACHE: Duration = Duration::from_secs(30);
/// Prefix of the kept findings.
const FINDING_KEY: &str = "gp247:alert:finding:";
/// Prefix of the last critical finding of each check that is critical.
const CRITICAL_KEY: &str = "gp247:alert:critical:";
/// How long such a finding lasts at most.
const CRITICAL_TTL: Duration = Duration::from_secs(400 * 24 * 3600);
/// Prefix of the locks of the checks running.
const RUNNING_KEY: &str = "gp247:alert:running:";
/// The number of critical alerts.
const COUNT_KEY: &str = "gp247:alert:critical-count";
/// How long that number is shown without a refresh.
const COUNT_TTL: Duration = Duration::from_secs(3600);

/// A check was found critical that was not before. Dispatched once, until the check is found better again.
///
/// WHY without the offending items: they may repeat what a stranger typed, and listeners send the text on.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
#[derive(Debug, Clone, Event)]
pub struct AlertBecameCritical {
    /// Name of the check.
    pub check: String,
    /// Text of the alert.
    pub text: Notice,
    /// Explanation in English, for a text without a translation.
    pub detail: String,
}

/// Which checks run again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rerun {
    /// Those without a kept finding.
    Missing,
    /// Those too whose finding would be gone before the next scheduled refresh.
    Ending,
    /// All of them.
    All,
}

/// Every alert, most urgent first: the kept findings, and fresh ones for the checks without any.
///
/// # Errors
///
/// The checks cannot be resolved.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub async fn alerts() -> laravel::Result<Vec<Finding>> {
    collect(Rerun::Missing).await
}

/// Every alert, all checks run again.
///
/// # Errors
///
/// The checks cannot be resolved.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts-page
pub async fn recheck() -> laravel::Result<Vec<Finding>> {
    collect(Rerun::All).await
}

/// The scheduled refresh: runs the checks whose finding ends before the next one, so a check that asked to be run seldom
/// is.
///
/// # Errors
///
/// The checks cannot be resolved.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub async fn refresh() -> laravel::Result<Vec<Finding>> {
    collect(Rerun::Ending).await
}

/// The number of critical alerts as last counted; it never runs a check. `None` when nobody counted lately.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub async fn critical_count() -> Option<usize> {
    match cache::get::<usize>(COUNT_KEY).await {
        Ok(count) => count,
        Err(error) => {
            tracing::warn!(%error, "the number of critical alerts is unavailable");
            None
        }
    }
}

/// Finds the state of every check whose precondition holds, as the doctor does.
async fn collect(rerun: Rerun) -> laravel::Result<Vec<Finding>> {
    let database = InstallProbe::database().await.is_ok();
    let installed = database && InstallProbe::installed().await.unwrap_or(false);
    let checks = laravel::resolve::<HealthChecks>().await?;
    let checks: Vec<Arc<dyn HealthCheck>> = checks
        .iter()
        .filter(|check| match check.needs() {
            Precondition::None => true,
            Precondition::Database => database,
            Precondition::Installed => installed,
        })
        .cloned()
        .collect();
    let found: laravel::Result<Vec<Finding>> =
        task::map(checks, AT_ONCE, |check| async move { Ok(find(check, rerun).await) }).await;
    let findings = found?;
    let critical = findings
        .iter()
        .filter(|finding| finding.level == AlertLevel::Critical)
        .count();
    // WHY only then: without the database hardly any check ran, and the number would be too low.
    if database && let Err(error) = cache::put(COUNT_KEY, critical, COUNT_TTL).await {
        tracing::warn!(%error, "the number of critical alerts could not be kept");
    }
    Ok(by_urgency(findings))
}

/// The state of one check. One that gives no answer is still critical when that is the last thing known of it.
async fn find(check: Arc<dyn HealthCheck>, rerun: Rerun) -> Finding {
    let name = check.name();
    let finding = match kept(name).await {
        Some(finding) if stays(&finding, &*check, rerun) => finding,
        _ => match task::timeout(CHECK_TIMEOUT, task::spawn(look(check))).await {
            Ok(Ok(Some(finding))) => finding,
            _ => {
                tracing::error!(check = name, "health check gave no answer in time");
                let finding = Finding::new(name, None, laravel::now().timestamp().as_second());
                keep(&finding, MIN_CACHE).await;
                finding
            }
        },
    };
    if finding.level != AlertLevel::Unchecked {
        return finding;
    }
    match cache::get::<Finding>(&critical_key(name)).await {
        Ok(Some(critical)) => critical,
        _ => finding,
    }
}

/// Whether the kept `finding` is good enough.
fn stays(finding: &Finding, check: &dyn HealthCheck, rerun: Rerun) -> bool {
    let age = laravel::now().timestamp().as_second() - finding.checked_at;
    match rerun {
        Rerun::Missing => true,
        Rerun::Ending => Duration::from_secs(age.unsigned_abs()) + REFRESH_EVERY < lifetime(check),
        Rerun::All => false,
    }
}

/// How long a finding of `check` is kept.
fn lifetime(check: &dyn HealthCheck) -> Duration {
    check.cache_for().max(MIN_CACHE)
}

/// Runs `check`, or waits for the run somebody else started and takes its finding.
async fn look(check: Arc<dyn HealthCheck>) -> Option<Finding> {
    let running = format!("{RUNNING_KEY}{}", check.name());
    let alone = async || {
        cache::lock(&running, RUN_LIMIT + CHECK_TIMEOUT)?
            .get(async || Ok(run(&*check).await))
            .await
    };
    match alone().await {
        Ok(Some(finding)) => Some(finding),
        Ok(None) => {
            cache::lock(&running, CHECK_TIMEOUT)
                .ok()?
                .block(CHECK_TIMEOUT)
                .get(async || Ok(()))
                .await
                .ok()?;
            kept(check.name()).await
        }
        Err(error) => {
            // WHY run it all the same: a cache that does not answer is one of the things checks are there to tell.
            tracing::warn!(%error, check = check.name(), "health check runs without its lock");
            Some(run(&*check).await)
        }
    }
}

/// Runs `check`, keeps what it found and tells listeners.
async fn run(check: &dyn HealthCheck) -> Finding {
    let report = match task::timeout(RUN_LIMIT, check.run()).await {
        Ok(Ok(report)) => Some(report),
        Ok(Err(error)) => {
            tracing::error!(check = check.name(), error = %format!("{error:#}"), "health check failed");
            None
        }
        Err(_) => {
            tracing::error!(check = check.name(), "health check was broken off");
            None
        }
    };
    let finding = Finding::new(check.name(), report, laravel::now().timestamp().as_second());
    keep(&finding, lifetime(check)).await;
    if let Err(error) = announce(&finding).await {
        tracing::warn!(%error, check = %finding.name, "a change of an alert was not announced");
    }
    finding
}

/// The kept finding of check `name`.
async fn kept(name: &str) -> Option<Finding> {
    cache::get::<Finding>(&format!("{FINDING_KEY}{name}"))
        .await
        .ok()
        .flatten()
}

/// Keeps `finding` for `lifetime`.
async fn keep(finding: &Finding, lifetime: Duration) {
    let key = format!("{FINDING_KEY}{}", finding.name);
    if let Err(error) = cache::put(&key, finding, lifetime).await {
        tracing::warn!(%error, check = %finding.name, "alert could not be kept");
    }
}

/// Key of the last critical finding of check `name`.
fn critical_key(name: &str) -> String {
    format!("{CRITICAL_KEY}{name}")
}

/// Tells listeners when a check has just become critical. A check that could not run says nothing either way.
async fn announce(finding: &Finding) -> laravel::Result<()> {
    let key = critical_key(&finding.name);
    match finding.level {
        AlertLevel::Unchecked => Ok(()),
        // WHY kept first: two servers may find it at once, and only the one that adds the finding tells.
        AlertLevel::Critical if cache::add(&key, finding, CRITICAL_TTL).await? => {
            let event = AlertBecameCritical {
                check: finding.name.clone(),
                text: finding.text(),
                detail: finding.detail.clone(),
            };
            let told = event.dispatch().await;
            if told.is_err() {
                // WHY: the next run then tries again, instead of nobody ever hearing of it.
                cache::forget(&key).await?;
            }
            told
        }
        AlertLevel::Critical => cache::put(&key, finding, CRITICAL_TTL).await,
        _ => cache::forget(&key).await.map(drop),
    }
}
