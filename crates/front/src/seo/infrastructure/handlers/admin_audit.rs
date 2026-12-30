//! Admin screen "SEO check" (`seo_audit`): the last result of the store's check, a button that runs it again on the
//! queue, and the clean-up of SEO rows whose content is gone.
// @aidlc-unit seo
// @aidlc-story US-SEO-audit
// @aidlc-adr ADR-seo-audit-and-health

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::seo::application::audit;
use crate::seo::domain::audit::{Finding, Level};
use crate::seo::infrastructure::jobs::{audit_pending, request_audit};

/// A finding with its translated title key.
#[derive(Debug, Serialize)]
struct FindingView {
    #[serde(flatten)]
    finding: Finding,
    label: String,
}

/// The "SEO check" screen.
///
/// # Errors
///
/// Cache failures.
///
/// AI-DLC: unit seo · story US-SEO-audit
pub async fn index(scope: AdminStore) -> laravel::Result<Page> {
    let store = scope.store();
    let result = audit::latest(store).await;
    let view = |level: Level| -> Vec<FindingView> {
        result
            .iter()
            .flat_map(|run| run.findings.iter())
            .filter(|finding| finding.level == level)
            .map(|finding| FindingView {
                label: finding.code.label_key(),
                finding: finding.clone(),
            })
            .collect()
    };
    let running = audit_pending(store).await;
    Ok(inertia::render(
        "front::seo/Audit",
        props! {
            "checkedAt" => result.as_ref().map(|run| run.checked_at.clone()),
            "complete" => result.as_ref().is_none_or(|run| run.complete),
            "toFix" => view(Level::Fix),
            "toReview" => view(Level::Review),
            "running" => running,
        },
    ))
}

/// Empty body of the screen's buttons.
#[laravel::input]
#[validate(authenticated)]
pub struct AuditAction {}

/// Queues a run of the store's check.
///
/// # Errors
///
/// Queue failures.
///
/// AI-DLC: unit seo · story US-SEO-audit
pub async fn run(scope: AdminStore, Valid(_form): Valid<AuditAction>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    request_audit(scope.store()).await?;
    inertia::flash(STATUS_FLASH, labels.get("admin.seo_audit.started", &[]))?;
    Ok(Redirect::to(route!(index)?))
}

/// Removes SEO rows whose content is gone, then checks again.
///
/// # Errors
///
/// Database or queue failures.
///
/// AI-DLC: unit seo · story US-SEO-audit
pub async fn clean(scope: AdminStore, Valid(_form): Valid<AuditAction>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let removed = audit::clean_orphans(scope.store()).await?;
    request_audit(scope.store()).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.seo_audit.cleaned", &[("count", &removed.to_string())]),
    )?;
    Ok(Redirect::to(route!(index)?))
}
