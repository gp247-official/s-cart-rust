//! Login throttle of an audience, shared by every sign-in channel of that audience (admin web form, admin
//! API): every attempt counts before the password is checked, per account + client, per client across
//! accounts and per account across clients (US-AUI-admin-login-throttle, S-Cart PHP `LoginThrottle`).
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-admin-login-throttle
// @aidlc-adr ADR-admin-shell-admin-authentication

use std::time::Duration;

use laravel::hash::{self, MAX_PASSWORD_BYTES, Password, PasswordHash};
use laravel::rate_limit::{self, Limit, TooManyAttempts};

use crate::admin_shell::domain::login_throttle::{
    AttemptLimit, DEFAULT_ACCOUNT_LIMIT, DEFAULT_ACCOUNT_TOTAL_LIMIT, DEFAULT_IP_LIMIT, account_key, account_total_key,
    ip_key,
};
use crate::compat_foundation::infrastructure::provider::CoreConfig;

/// An attempt refused for being one too many.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-log
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Throttled {
    /// How long to wait before the next attempt.
    pub wait: Duration,
    /// The time the limit counts over.
    pub window: Duration,
    /// The limit that was used up; the same for every attempt it refuses.
    pub key: String,
}

/// Attempt limits read from `GP247_LOGIN_THROTTLE` / `GP247_LOGIN_IP_THROTTLE` /
/// `GP247_LOGIN_ACCOUNT_THROTTLE`.
///
/// AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginThrottle {
    account: AttemptLimit,
    ip: AttemptLimit,
    account_total: AttemptLimit,
}

impl LoginThrottle {
    /// Limits of the core configuration; malformed values fall back to 5 per minute per account + client,
    /// 20 per minute per client and 30 per 15 minutes per account.
    pub fn from_config(config: &CoreConfig) -> Self {
        Self {
            account: AttemptLimit::parse(&config.login_throttle, DEFAULT_ACCOUNT_LIMIT),
            ip: AttemptLimit::parse(&config.login_ip_throttle, DEFAULT_IP_LIMIT),
            account_total: AttemptLimit::parse(&config.login_account_throttle, DEFAULT_ACCOUNT_TOTAL_LIMIT),
        }
    }

    /// Counts one attempt of `subject` from `ip` for `audience`. The limits are checked in turn (account +
    /// client, client, account); an attempt refused by one is not counted by the next.
    ///
    /// Returns `Ok(Err(refused))` when a limit is used up, with that limit and how long to wait.
    ///
    /// # Errors
    ///
    /// Returns an error when the cache store holding the counters fails.
    pub async fn attempt(&self, audience: &str, subject: &str, ip: &str) -> laravel::Result<Result<(), Throttled>> {
        let counters = [
            (account_key(audience, subject, ip), self.account),
            (ip_key(audience, ip), self.ip),
            (account_total_key(audience, subject), self.account_total),
        ];
        for (key, attempt_limit) in counters {
            if let Err(refused) = rate_limit::attempt(&key, limit(attempt_limit)).await? {
                return Ok(Err(Throttled {
                    wait: wait_of(&refused),
                    window: window(attempt_limit),
                    key,
                }));
            }
        }
        Ok(Ok(()))
    }

    /// Forgets the account's attempts after a successful sign-in; the per-client count is kept.
    ///
    /// # Errors
    ///
    /// Returns an error when the cache store fails.
    pub async fn succeeded(&self, audience: &str, subject: &str, ip: &str) -> laravel::Result<()> {
        rate_limit::clear(&account_key(audience, subject, ip)).await?;
        rate_limit::clear(&account_total_key(audience, subject)).await
    }
}

/// Whether `password` is the one `stored` was made from; `None` when there is no account, or one without a password.
/// Every sign-in channel asks here, after [`LoginThrottle::attempt`] and before it looks whether the account is locked.
///
/// A refusal takes as long whether or not the account exists, so the time of an answer names no account.
///
/// WHY not the framework's `Auth::validate`: since 0.6 it allows five tries a minute, which cannot be changed, so a higher
/// limit set by the owner would not count.
///
/// AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
pub async fn password_matches(password: &Password, stored: Option<&PasswordHash>) -> bool {
    match stored {
        // WHY both: a hash made with another cost (an imported one) takes another time to check.
        Some(stored) if hash::needs_rehash(stored) => {
            tokio::join!(hash::check(password, stored), spend_checking_time(password)).0
        }
        Some(stored) => hash::check(password, stored).await,
        None => {
            spend_checking_time(password).await;
            false
        }
    }
}

/// Spends the time checking a password takes.
async fn spend_checking_time(password: &Password) {
    let text = password.as_str();
    let mut end = text.len().min(MAX_PASSWORD_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    // WHY ignored: only the time it takes matters.
    let _ = hash::make(&text[..end]).await;
}

/// Seconds to show in the "try again in :seconds seconds" message, at least 1.
pub fn wait_seconds(wait: Duration) -> u64 {
    wait.as_secs().saturating_add(u64::from(wait.subsec_nanos() > 0)).max(1)
}

/// How long a refused attempt must wait.
fn wait_of(refused: &TooManyAttempts) -> Duration {
    Duration::from(refused.retry_after())
}

/// Framework limit for an attempt limit.
fn limit(limit: AttemptLimit) -> Limit {
    Limit::per(limit.max.max(1), window(limit))
}

/// The time `limit` counts over.
fn window(limit: AttemptLimit) -> Duration {
    Duration::from_secs(u64::from(limit.minutes.max(1)) * 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_are_shown_in_whole_seconds_rounded_up() {
        assert_eq!(wait_seconds(Duration::from_millis(1)), 1);
        assert_eq!(wait_seconds(Duration::from_millis(59_200)), 60);
        assert_eq!(wait_seconds(Duration::from_secs(30)), 30);
        assert_eq!(wait_seconds(Duration::ZERO), 1);
    }

    #[test]
    fn limits_become_framework_limits_per_window() {
        // WHY: since 0.3.0 `Limit` exposes no accessors, so the result is compared with the framework's own limits.
        assert_eq!(
            limit(AttemptLimit { max: 5, minutes: 2 }),
            Limit::per(5, Duration::from_secs(120))
        );
        assert_eq!(limit(AttemptLimit { max: 0, minutes: 0 }), Limit::per_minute(1));
    }
}
