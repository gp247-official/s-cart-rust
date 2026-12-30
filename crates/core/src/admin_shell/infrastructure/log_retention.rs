//! Daily removal of the rows of the operation log and of the failed sign-ins that are past their time. It only ever
//! removes by age; what it removed cannot be brought back except from a backup of the database.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-livewire-operation-log
// @aidlc-story US-admin-shell-login-failure-log
// @aidlc-adr ADR-admin-shell-operation-log-middleware

use laravel::container::Registrar;

use crate::admin_shell::application::{login_failures, operation_log};
use crate::admin_shell::domain::operation_log::keep_days;
use crate::admin_shell::domain::{login_failure as failure, operation_log as log};
use crate::compat_foundation::infrastructure::provider::CoreConfig;

/// Name of the scheduled task.
pub const TASK: &str = "gp247-admin-log-retention";

/// Schedules the removal, once a day on one runner.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
pub fn register(app: &mut Registrar) {
    app.schedule()
        .call(remove_old_rows)
        .name(TASK)
        .daily()
        .on_one_runner()
        .without_overlapping();
}

/// Removes the old rows of both tables; the failure of one does not keep the other from being cleaned.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-log
pub async fn remove_old_rows() {
    let config = laravel::config();
    let core = config.section::<CoreConfig>();
    let now = laravel::now();
    let days = keep_days(&core.admin_log_keep_days, log::DEFAULT_KEEP_DAYS, log::MIN_KEEP_DAYS);
    report("operation log", operation_log::prune(&now, days).await);
    let days = login_failure_days();
    report("failed sign-ins", login_failures::prune(&now, days).await);
}

/// Days the failed sign-ins are kept.
pub fn login_failure_days() -> u32 {
    let config = laravel::config();
    keep_days(
        &config.section::<CoreConfig>().login_failure_keep_days,
        failure::DEFAULT_KEEP_DAYS,
        failure::MIN_KEEP_DAYS,
    )
}

/// Logs what was removed from `table`.
fn report(table: &str, removed: laravel::Result<u64>) {
    match removed {
        Ok(0) => {}
        Ok(removed) => tracing::info!(table, removed, "old rows removed"),
        Err(error) => tracing::warn!(table, %error, "old rows not removed"),
    }
}
