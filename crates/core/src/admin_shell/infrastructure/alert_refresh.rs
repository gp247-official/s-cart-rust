//! Runs the health checks every five minutes, so the header and the dashboard show fresh alerts without waiting for them
//! and listeners hear of a new critical one while nobody looks.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use laravel::container::Registrar;

use crate::admin_shell::application::system_alerts::refresh;

/// Name of the scheduled task.
pub const TASK: &str = "gp247-system-alerts";

/// Schedules the refresh on one runner.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub fn register(app: &mut Registrar) {
    app.schedule()
        .call(|| async {
            if let Err(error) = refresh().await {
                tracing::warn!(%error, "system alerts not refreshed");
            }
        })
        .name(TASK)
        // WHY five: `system_alerts::REFRESH_EVERY` counts on it.
        .every_five_minutes()
        .on_one_runner()
        .without_overlapping();
}
