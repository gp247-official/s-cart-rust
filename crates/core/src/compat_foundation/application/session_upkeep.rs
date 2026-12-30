//! Keeps the table of visitor sessions small, and says when it is not (ADR-compat-foundation-visitor-session-limit).
//!
//! The framework removes expired sessions by chance, on two requests of a hundred: after a flood nobody visits, they stay.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-visitor-session-limit
// @aidlc-adr ADR-compat-foundation-visitor-session-limit

use laravel::config::session::Driver;
use laravel::container::Registrar;
use laravel::db::{self, Builder, col};
use laravel::time::Timestamp;

use crate::system_cli::domain::health::{HealthLevel, HealthReport};
use crate::system_cli::{CheckFuture, HealthCheck, Precondition};

/// Name of the scheduled task.
pub const TASK: &str = "gp247-expired-sessions";
/// Stored sessions above which the doctor warns: with sessions of two hours, far more than the visitors of a site on one
/// server, and several hundred megabytes.
const MANY_SESSIONS: u64 = 500_000;

/// The table of the `database` session driver; `None` with another driver.
fn sessions() -> laravel::Result<Option<Builder>> {
    let config = &laravel::config().session;
    if !matches!(config.driver, Driver::Database) {
        return Ok(None);
    }
    let connection = match &config.connection {
        Some(name) => db::connection(name)?,
        None => db::default_connection()?,
    };
    Ok(Some(connection.table(config.table.as_str())))
}

/// Removes the sessions idle for longer than they last; returns how many.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-visitor-session-limit
pub async fn remove_expired() -> laravel::Result<u64> {
    let Some(sessions) = sessions()? else { return Ok(0) };
    let lifetime = *laravel::config().session.lifetime;
    let oldest = Timestamp::now().checked_sub(lifetime).unwrap_or(Timestamp::MIN);
    sessions.filter(col("last_activity").lt(oldest)).delete().await
}

/// Sessions stored now, expired ones included; `0` with another driver than `database`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-visitor-session-limit
pub async fn count() -> laravel::Result<u64> {
    match sessions()? {
        Some(sessions) => sessions.count().await,
        None => Ok(0),
    }
}

/// What the doctor says about `stored` sessions.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-visitor-session-limit
pub fn assess(stored: u64) -> HealthReport {
    if stored < MANY_SESSIONS {
        return HealthReport::new(HealthLevel::Ok, format!("{stored} visitor sessions are stored"));
    }
    HealthReport::new(
        HealthLevel::Warning,
        format!(
            "{stored} visitor sessions are stored, far more than visitors explain: check that the scheduler runs, block the \
             addresses that ask without end at the web server, or lower GP247_SESSIONS_PER_MINUTE"
        ),
    )
}

/// `sessions`: whether the table of visitor sessions keeps a sane size.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-visitor-session-limit
pub struct SessionTableCheck;

impl HealthCheck for SessionTableCheck {
    fn name(&self) -> &'static str {
        "sessions"
    }

    fn needs(&self) -> Precondition {
        Precondition::Database
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(assess(count().await?)) })
    }
}

/// Schedules the removal every hour, on one runner.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-visitor-session-limit
pub fn schedule(app: &mut Registrar) {
    app.schedule()
        .call(|| async {
            match remove_expired().await {
                Ok(0) => {}
                Ok(removed) => tracing::info!(removed, "expired visitor sessions removed"),
                Err(error) => tracing::warn!(%error, "expired visitor sessions not removed"),
            }
        })
        .name(TASK)
        .hourly()
        .on_one_runner()
        .without_overlapping();
}
