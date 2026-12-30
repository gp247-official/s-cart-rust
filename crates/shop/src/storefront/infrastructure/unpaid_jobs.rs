//! What the shop does on its own every five minutes about the orders of the storefront: cancel the ones nobody paid and
//! start the side effects a stopped server left behind. Each is a command too, to run by hand.
// @aidlc-unit storefront
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-story US-SADM-003
// @aidlc-adr ADR-storefront-checkout-payment-methods
// @aidlc-adr ADR-storefront-customer-mail

use gp247_core::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use laravel::container::Registrar;
use serde_json::json;

use crate::shop_admin::application::order::placed;
use crate::storefront::application::unpaid::cancel_overdue;

/// Scheduled task canceling the unpaid orders.
pub const CANCEL_TASK: &str = "gp247-orders-cancel-unpaid";
/// Scheduled task starting what never started.
pub const RESUME_TASK: &str = "gp247-order-effects-resume";

/// Registers both tasks.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub fn register(app: &mut Registrar) {
    app.schedule()
        .call(|| async {
            match cancel_overdue().await {
                Ok(run) if run.canceled > 0 => tracing::info!(canceled = run.canceled, "unpaid orders canceled"),
                Ok(_) => {}
                Err(error) => laravel::report(error),
            }
        })
        .name(CANCEL_TASK)
        .every_five_minutes()
        .on_one_runner();
    app.schedule()
        .call(|| async {
            match placed::resume().await {
                Ok(started) if started > 0 => {
                    tracing::info!(late = started, "side effects of placed orders had not begun")
                }
                Ok(_) => {}
                Err(error) => laravel::report(error),
            }
        })
        .name(RESUME_TASK)
        .every_five_minutes()
        .on_one_runner();
}

/// `gp247:orders-cancel-unpaid` — cancels the orders of the storefront nobody paid in time.
///
/// # Errors
///
/// Console or database failures.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
#[command("gp247:orders-cancel-unpaid")]
pub async fn cancel_unpaid_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:orders-cancel-unpaid", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let run = cancel_overdue().await?;
        Ok(report.success(
            console,
            json!({ "canceled": run.canceled, "failed": run.failed }),
            |console| {
                console.info(format!(
                    "Canceled {} unpaid order(s); {} could not be canceled.",
                    run.canceled, run.failed
                ));
            },
        ))
    })
    .await
}

/// `gp247:order-effects-resume` — starts the messages and hooks of placed orders that never started.
///
/// # Errors
///
/// Console, database or queue failures.
///
/// AI-DLC: unit storefront · story US-SADM-003
#[command("gp247:order-effects-resume")]
pub async fn resume_effects_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:order-effects-resume", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let started = placed::resume().await?;
        Ok(report.success(console, json!({ "started": started }), |console| {
            console.info(format!(
                "The side effects of {started} order(s) had not begun; those without a run were started."
            ));
        }))
    })
    .await
}
