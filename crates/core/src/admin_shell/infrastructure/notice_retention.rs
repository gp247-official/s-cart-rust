//! Daily removal of old notices, by age only; what it removed cannot be brought back except from a backup of the
//! database. What a notice was about — an order, a row of the operation log — is not touched.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

use laravel::container::Registrar;

use crate::admin_shell::application::notices::prune;
use crate::admin_shell::domain::notice::{DEFAULT_KEEP_DAYS, DEFAULT_READ_KEEP_DAYS, MIN_KEEP_DAYS};
use crate::admin_shell::domain::operation_log::keep_days;
use crate::compat_foundation::infrastructure::provider::CoreConfig;

/// Name of the scheduled task.
pub const TASK: &str = "gp247-admin-notice-retention";

/// Schedules the removal, once a day on one runner.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub fn register(app: &mut Registrar) {
    app.schedule()
        .call(remove_old_notices)
        .name(TASK)
        .daily()
        .on_one_runner()
        .without_overlapping();
}

/// Days a read notice, and any notice, is kept.
pub fn kept_days() -> (u32, u32) {
    let config = laravel::config();
    let core = config.section::<CoreConfig>();
    let days = keep_days(&core.notice_keep_days, DEFAULT_KEEP_DAYS, MIN_KEEP_DAYS);
    let read_days = keep_days(&core.notice_read_keep_days, DEFAULT_READ_KEEP_DAYS, MIN_KEEP_DAYS);
    (read_days.min(days), days)
}

/// Removes the notices past their time.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn remove_old_notices() {
    let (read_days, days) = kept_days();
    match prune(read_days, days).await {
        Ok(0) => {}
        Ok(removed) => tracing::info!(removed, "old notices removed"),
        Err(error) => tracing::warn!(%error, "old notices not removed"),
    }
}
