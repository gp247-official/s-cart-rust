//! Check of the failed sign-ins of the last 24 hours.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-login-failure-alert
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use std::time::Duration;

use laravel::cache;
use laravel::db;

use crate::admin_shell::application::login_failures::{WRITE_ERROR_FLAG, audiences};
use crate::admin_shell::application::password_policy::ADMIN_AUDIENCE;
use crate::admin_shell::domain::operation_log::clean_text;
use crate::admin_shell::domain::system_alert::{SignInFailures, assess_sign_ins};
use crate::system_cli::domain::health::AlertFix;
use crate::system_cli::{CheckFuture, HealthCheck};

/// Characters shown of a name somebody typed.
const MAX_NAME: usize = 40;

/// `login_failures`: signs that somebody guesses passwords.
pub struct LoginFailuresCheck;

/// Counts of one day.
#[derive(Debug, db::FromRow)]
struct Counts {
    administrators: i64,
    blocked: i64,
    addresses: i64,
    addresses_on_accounts: i64,
    others: i64,
}

impl HealthCheck for LoginFailuresCheck {
    fn name(&self) -> &'static str {
        "login_failures"
    }

    fn cache_for(&self) -> Duration {
        Duration::from_secs(300)
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "login_failures",
            label: "admin.alerts.fix_login_failures",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(assess_sign_ins(&last_day().await?)) })
    }
}

/// `name` as somebody typed it, cut and without the invisible characters that turn the text around it or hide in it.
fn shown_name(name: &str) -> String {
    let visible: String = name
        .chars()
        .filter(|c| !matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
        .collect();
    clean_text(&visible, MAX_NAME)
}

/// The failed sign-ins of the last 24 hours.
async fn last_day() -> laravel::Result<SignInFailures> {
    let group = ADMIN_AUDIENCE;
    let since = laravel::now().timestamp().as_second() - 24 * 3600;
    let counts = db::query!(
        "SELECT count(*) FILTER (WHERE audience = {group}) AS administrators,
                count(*) FILTER (WHERE audience = {group} AND reason = 'throttled') AS blocked,
                count(DISTINCT ip) FILTER (WHERE audience = {group}) AS addresses,
                count(DISTINCT ip) FILTER (WHERE audience = {group} AND account_id IS NOT NULL) AS addresses_on_accounts,
                count(*) FILTER (WHERE audience <> {group}) AS others
         FROM gp247_admin_login_failure WHERE created_at >= to_timestamp({since}) AT TIME ZONE 'UTC'"
    )
    .select_as::<Counts>()
    .await?
    .pop();
    let mut failures = SignInFailures {
        recorded: audiences().await?.contains(group),
        missed: cache::get::<bool>(WRITE_ERROR_FLAG).await?.unwrap_or(false),
        ..SignInFailures::default()
    };
    if let Some(counts) = counts {
        failures.administrators = counts.administrators.unsigned_abs();
        failures.blocked = counts.blocked.unsigned_abs();
        failures.addresses = counts.addresses.unsigned_abs();
        failures.addresses_on_accounts = counts.addresses_on_accounts.unsigned_abs();
        failures.others = counts.others.unsigned_abs();
    }
    if failures.administrators > 0 {
        failures.top = most_frequent(since).await?;
    }
    Ok(failures)
}

/// The three most frequent addresses and names typed of the administrators' failures. Other groups are left out: these
/// lines name people.
async fn most_frequent(since: i64) -> laravel::Result<Vec<String>> {
    let group = ADMIN_AUDIENCE;
    let addresses = db::query!(
        "SELECT ip, count(*) FROM gp247_admin_login_failure
         WHERE audience = {group} AND ip IS NOT NULL AND created_at >= to_timestamp({since}) AT TIME ZONE 'UTC'
         GROUP BY ip ORDER BY count(*) DESC, ip LIMIT 3"
    )
    .select_as::<(String, i64)>()
    .await?;
    let names = db::query!(
        "SELECT identity, count(*) FROM gp247_admin_login_failure
         WHERE audience = {group} AND identity IS NOT NULL AND created_at >= to_timestamp({since}) AT TIME ZONE 'UTC'
         GROUP BY identity ORDER BY count(*) DESC, identity LIMIT 3"
    )
    .select_as::<(String, i64)>()
    .await?;
    let quoted = names
        .into_iter()
        .map(|(name, times)| (format!("\"{}\"", shown_name(&name)), times));
    Ok(addresses
        .into_iter()
        .chain(quoted)
        .map(|(what, times)| format!("{what}: {times}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_name_cannot_turn_the_text_around_it() {
        assert_eq!(shown_name("ad\u{202e}nim\u{200b}\u{7}"), "adnim");
        assert_eq!(shown_name("Nguyễn 田中"), "Nguyễn 田中");
        assert_eq!(shown_name(&"x".repeat(80)).len(), MAX_NAME);
    }
}
