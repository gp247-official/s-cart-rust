//! One confirmation gate for every command that changes data.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-admin-password-reset
// @aidlc-adr ADR-system-cli-confirmation-gate

use laravel::console::{Console, PromptError};
use serde_json::{Value, json};

use super::report::CommandReport;
use crate::system_cli::application::envelope::ErrorCode;

/// Message of `confirmation_required`.
pub const CONFIRMATION_REQUIRED_MESSAGE: &str =
    "This command changes data and nobody can confirm it here; run it again with --force.";

/// What the gate decided.
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// Go ahead.
    Proceed,
    /// Nothing changed; the run ended with this exit code (`confirmation_required` or canceled).
    Stop(u8),
}

/// Asks before a change: `--force` proceeds; `--json` or no terminal ends with `confirmation_required`
/// (nothing changed, exit 1); otherwise `consequences` are shown and a "no" ends the run as canceled
/// (`data.canceled = true`, exit 0).
///
/// # Errors
///
/// Prompt failures other than "no terminal" (Ctrl+C exits with status 130 through the framework).
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub async fn confirm_or_refuse(
    console: &mut Console,
    report: &mut CommandReport,
    question: &str,
    consequences: &str,
    force: bool,
) -> laravel::Result<Gate> {
    if force {
        return Ok(Gate::Proceed);
    }
    if report.is_json() {
        return Ok(Gate::Stop(refuse(console, report)));
    }
    console.warn(consequences);
    // WHY: no default — without a terminal (pipe, cron, `--no-interaction`) the prompt fails instead of
    // answering "no" silently, so the caller learns it needs `--force`.
    match console.confirm(question).await {
        Ok(true) => Ok(Gate::Proceed),
        Ok(false) => Ok(Gate::Stop(report.success(
            console,
            json!({ "canceled": true }),
            |console| console.info("Canceled; nothing was changed."),
        ))),
        Err(PromptError::NonInteractive(_)) => Ok(Gate::Stop(refuse(console, report))),
        Err(error) => Err(error.into()),
    }
}

/// Ends the run with `confirmation_required`.
fn refuse(console: &mut Console, report: &mut CommandReport) -> u8 {
    report.failure(
        console,
        ErrorCode::CONFIRMATION_REQUIRED,
        CONFIRMATION_REQUIRED_MESSAGE,
        Value::Null,
    )
}
