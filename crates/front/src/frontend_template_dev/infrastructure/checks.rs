//! Health check `shipped_templates`: whether the templates shipped in the binary (GP247Front) pass the package check.
//! It checks a scratch copy, so `gp247:doctor` run as any user leaves the template storage untouched; a template that
//! fails is not served (the base screens stand in), which must be fixed before going live.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-template-vendor-resident
// @aidlc-adr ADR-frontend-template-dev-bundled-default-template

use std::time::Duration;

use gp247_core::system_cli::application::health_checks::{CheckFuture, HealthCheck};
use gp247_core::system_cli::domain::health::{HealthLevel, HealthReport};

use crate::frontend_template_dev::application::render::ThemeEngine;
use crate::frontend_template_dev::application::theme_engine::RenderError;

/// The shipped templates check.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub struct ShippedTemplatesCheck;

/// The report for `problems` found in `shipped` templates.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub fn report(shipped: usize, problems: Vec<String>) -> HealthReport {
    if problems.is_empty() {
        HealthReport::new(
            HealthLevel::Ok,
            format!("{shipped} shipped template(s) pass the package check"),
        )
    } else {
        HealthReport::new(
            HealthLevel::Critical,
            "a shipped template fails the package check; the base screens stand in",
        )
        .with_items(problems)
    }
}

/// Whether `problem` only says that the site was too busy to render the template, which tells nothing about it.
fn is_passing(problem: &str) -> bool {
    // WHY by its text: the package check reports texts, and these errors differ only in the view they name.
    [RenderError::Busy, RenderError::Timeout, RenderError::Aborted]
        .iter()
        .any(|error| {
            let text = error(String::new()).to_string();
            text.split_once("``")
                .is_some_and(|(_, reason)| problem.ends_with(reason))
        })
}

impl HealthCheck for ShippedTemplatesCheck {
    fn name(&self) -> &'static str {
        "shipped_templates"
    }

    /// It writes and renders every template, which only change with the application.
    fn cache_for(&self) -> Duration {
        Duration::from_secs(3600)
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let engine = laravel::resolve::<ThemeEngine>().await?;
            let (passing, problems): (Vec<_>, Vec<_>) = engine
                .check_shipped()
                .await
                .into_iter()
                .partition(|problem| is_passing(problem));
            if problems.is_empty() && !passing.is_empty() {
                return Err(laravel::Error::msg(passing.join("; ")));
            }
            Ok(report(engine.shipped_count(), problems))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_renderer_says_nothing_about_a_template() {
        let view = || "views/screen/home.html".to_string();
        for error in [
            RenderError::Busy(view()),
            RenderError::Timeout(view()),
            RenderError::Aborted(view()),
        ] {
            assert!(is_passing(&format!("shipped template in x: {error}")), "{error}");
        }
        assert!(!is_passing(&RenderError::OutOfFuel(view()).to_string()));
        assert!(!is_passing("views/screen/home.html: bad"));
    }

    #[test]
    fn a_failing_shipped_template_is_critical() {
        assert_eq!(report(1, Vec::new()).level, HealthLevel::Ok);
        assert_eq!(
            report(1, vec!["views/screen/home.html: bad".into()]).level,
            HealthLevel::Critical
        );
    }
}
