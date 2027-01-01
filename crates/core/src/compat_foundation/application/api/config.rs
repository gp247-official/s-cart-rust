//! `GP247_API_*` settings of the server, named as in S-Cart PHP.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-config-naming
// @aidlc-story US-CMP-api-token-lifetime
// @aidlc-story US-CMP-api-throttle-per-account

use laravel::config::Section;

/// Shortest life of an access token that a refresh token renews, in minutes.
const MIN_ACCESS_MINUTES: i64 = 5;
/// Longest life of any token, in days: a mistyped number must not make tokens that never end.
const MAX_DAYS: i64 = 3650;
const MINUTE: i64 = 60;
const DAY: i64 = 24 * 60 * MINUTE;

/// Settings of the REST API.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-config-naming
#[derive(Debug, Clone, Section)]
pub struct ApiConfig {
    /// Whether the API exists on this server; `false` (`GP247_API_MODE=0`) registers no route, whatever the owner switched on.
    #[env("GP247_API_MODE", default = true)]
    pub mode: bool,
    /// Requests per minute of an account, or of an address while nobody is signed in.
    #[env("GP247_API_THROTTLE", default = 1000)]
    pub throttle: u32,
    /// Times a minute an administrator's account may change something; a list counts once.
    #[env("GP247_API_WRITE_THROTTLE", default = 300)]
    pub write_throttle: u32,
    /// Times a minute one network may open an account, ask for a link or set a password with one.
    #[env("GP247_API_ACCOUNT_THROTTLE", default = 5)]
    pub account_throttle: u32,
    /// Days the token of a customer lives.
    #[env("GP247_API_TOKEN_EXPIRE_DEFAULT", default = 7)]
    pub customer_days: i64,
    /// Days it lives when the application asks to be remembered.
    #[env("GP247_API_REMEMBER", default = 30)]
    pub customer_remember_days: i64,
    /// Days a customer's refresh token can be exchanged, counted from the sign-in.
    #[env("GP247_API_REFRESH_DAYS", default = 30)]
    pub customer_refresh_days: i64,
    /// Days the token of an administrator lives.
    #[env("GP247_API_TOKEN_EXPIRE_ADMIN_DEFAULT", default = 7)]
    pub admin_days: i64,
    /// Days it lives when the application asks to be remembered.
    #[env("GP247_API_REMEMBER_ADMIN", default = 30)]
    pub admin_remember_days: i64,
    /// Minutes an access token lives when a refresh token comes with it.
    #[env("GP247_API_ACCESS_MINUTES", default = 60)]
    pub access_minutes: i64,
    /// Days an administrator's refresh token can be exchanged, counted from the sign-in.
    #[env("GP247_API_REFRESH_ADMIN_DAYS", default = 7)]
    pub admin_refresh_days: i64,
    /// Seconds a shared cache may keep a public answer; `0` has it ask every time.
    #[env("GP247_API_PUBLIC_MAX_AGE", default = 0)]
    pub public_max_age: u32,
    /// Kinds of record one request may include.
    #[env("GP247_API_MAX_INCLUDE", default = 3)]
    pub max_include: usize,
}

/// How long the tokens of a new session live, in seconds.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-token-lifetime
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenLife {
    /// Life of the access token.
    pub access: i64,
    /// Life of the session when its access token can be renewed; `None` for a session without a refresh token.
    pub refresh: Option<i64>,
}

impl ApiConfig {
    /// Life of the tokens of an administrator signing in.
    pub fn admin_life(&self, remember: bool, with_refresh: bool) -> TokenLife {
        self.life(
            [self.admin_days, self.admin_remember_days, self.admin_refresh_days],
            remember,
            with_refresh,
        )
    }

    /// Life of the tokens of a customer signing in.
    pub fn customer_life(&self, remember: bool, with_refresh: bool) -> TokenLife {
        self.life(
            [
                self.customer_days,
                self.customer_remember_days,
                self.customer_refresh_days,
            ],
            remember,
            with_refresh,
        )
    }

    /// Life of new tokens, from the days a token lives, lives when remembered, and can be renewed.
    fn life(&self, [plain, remembered, renewed]: [i64; 3], remember: bool, with_refresh: bool) -> TokenLife {
        if with_refresh {
            TokenLife {
                access: self.renewed_access(),
                refresh: Some(days(renewed)),
            }
        } else {
            TokenLife {
                access: days(if remember { remembered } else { plain }),
                refresh: None,
            }
        }
    }

    /// Life of an access token that a refresh token renews.
    pub fn renewed_access(&self) -> i64 {
        self.access_minutes.clamp(MIN_ACCESS_MINUTES, MAX_DAYS * 24 * 60) * MINUTE
    }
}

/// `count` days in seconds, at least one.
fn days(count: i64) -> i64 {
    count.clamp(1, MAX_DAYS) * DAY
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> ApiConfig {
        ApiConfig {
            mode: true,
            throttle: 1000,
            write_throttle: 300,
            account_throttle: 5,
            customer_days: 7,
            customer_remember_days: 30,
            customer_refresh_days: 30,
            admin_days: 7,
            admin_remember_days: 30,
            access_minutes: 60,
            admin_refresh_days: 7,
            public_max_age: 0,
            max_include: 3,
        }
    }

    #[test]
    fn a_token_lives_as_long_as_the_application_asked_for() {
        let life = |remember, with_refresh| config().admin_life(remember, with_refresh);
        assert_eq!(
            life(false, false),
            TokenLife {
                access: 7 * DAY,
                refresh: None
            }
        );
        assert_eq!(
            life(true, false),
            TokenLife {
                access: 30 * DAY,
                refresh: None
            }
        );
        let renewed = TokenLife {
            access: 60 * MINUTE,
            refresh: Some(7 * DAY),
        };
        assert_eq!(life(false, true), renewed);
        assert_eq!(
            life(true, true),
            renewed,
            "remembering changes nothing for a session that is renewed"
        );
        assert_eq!(config().customer_life(true, false).access, 30 * DAY);
        assert_eq!(config().customer_life(false, true).refresh, Some(30 * DAY));
    }

    #[test]
    fn numbers_out_of_reason_are_brought_back_into_it() {
        let odd = ApiConfig {
            admin_days: 0,
            access_minutes: -3,
            admin_refresh_days: i64::MAX,
            ..config()
        };
        assert_eq!(odd.admin_life(false, false).access, DAY);
        assert_eq!(odd.admin_life(false, true).access, 5 * MINUTE);
        assert_eq!(odd.admin_life(false, true).refresh, Some(MAX_DAYS * DAY));
    }
}
