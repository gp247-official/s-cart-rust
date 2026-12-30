//! Login attempt limits shared by every sign-in channel of an audience (admin web form, admin API), as in
//! S-Cart PHP `LoginThrottle`: every attempt counts before the password is checked, per account + IP and per
//! IP across accounts (US-AUI-admin-login-throttle). The Rust edition adds a per-account limit across every
//! address, so an attacker rotating addresses (an IPv6 range, a botnet) cannot guess one password for ever;
//! IPv6 clients count per /64, the block a single subscriber usually holds.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-admin-login-throttle
// @aidlc-adr ADR-admin-shell-admin-authentication

use std::net::IpAddr;

/// Attempts per account and IP when `GP247_LOGIN_THROTTLE` is unset or malformed.
pub const DEFAULT_ACCOUNT_LIMIT: AttemptLimit = AttemptLimit { max: 5, minutes: 1 };
/// Attempts per IP when `GP247_LOGIN_IP_THROTTLE` is unset or malformed.
pub const DEFAULT_IP_LIMIT: AttemptLimit = AttemptLimit { max: 20, minutes: 1 };
/// Attempts per account from every address when `GP247_LOGIN_ACCOUNT_THROTTLE` is unset or malformed.
pub const DEFAULT_ACCOUNT_TOTAL_LIMIT: AttemptLimit = AttemptLimit { max: 30, minutes: 15 };

/// `max` attempts per `minutes`, written `"5,1"` in the environment like S-Cart PHP.
///
/// AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttemptLimit {
    /// Attempts allowed in the window (at least 1).
    pub max: u32,
    /// Window length in minutes (at least 1).
    pub minutes: u32,
}

impl AttemptLimit {
    /// Reads `"<max>,<minutes>"`; a missing or unreadable part falls back to `fallback`'s, and values below 1
    /// become 1 (PHP `max(1, (int) …)`).
    pub fn parse(raw: &str, fallback: Self) -> Self {
        let mut parts = raw.split(',').map(str::trim);
        let read = |part: Option<&str>, default: u32| {
            part.and_then(|value| value.parse::<i64>().ok())
                .map_or(default, |value| u32::try_from(value.max(1)).unwrap_or(u32::MAX))
        };
        Self {
            max: read(parts.next(), fallback.max),
            minutes: read(parts.next(), fallback.minutes),
        }
    }
}

/// Who a login attempt is about: the account id when the typed name resolves to an account, else the typed
/// name lower-cased and trimmed — so guessing case or spaces does not open a fresh counter.
///
/// AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
pub fn subject(account_id: Option<&str>, identity: &str) -> String {
    match account_id.filter(|id| !id.is_empty()) {
        Some(id) => format!("id:{id}"),
        None => format!("name:{}", identity.trim().to_lowercase()),
    }
}

/// The client an address counts as: an IPv4 address (IPv4-mapped IPv6 included) as itself, an IPv6 address
/// as its /64 block; anything unreadable as typed.
///
/// AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
pub fn client(ip: &str) -> String {
    match ip.trim().parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let [a, b, c, d, ..] = v6.segments();
                format!("{a:x}:{b:x}:{c:x}:{d:x}::/64")
            }
        },
        Ok(IpAddr::V4(v4)) => v4.to_string(),
        Err(_) => ip.to_string(),
    }
}

/// Counter key of an audience's account + client limit.
pub fn account_key(audience: &str, subject: &str, ip: &str) -> String {
    format!("gp247-login|{audience}|{subject}|{}", client(ip))
}

/// Counter key of an audience's per-client limit.
pub fn ip_key(audience: &str, ip: &str) -> String {
    format!("gp247-login-ip|{audience}|{}", client(ip))
}

/// Counter key of an audience's per-account limit across every client.
pub fn account_total_key(audience: &str, subject: &str) -> String {
    format!("gp247-login-account|{audience}|{subject}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_read_like_php() {
        assert_eq!(AttemptLimit::parse("5,1", DEFAULT_IP_LIMIT), DEFAULT_ACCOUNT_LIMIT);
        assert_eq!(
            AttemptLimit::parse(" 10 , 2 ", DEFAULT_ACCOUNT_LIMIT),
            AttemptLimit { max: 10, minutes: 2 }
        );
        assert_eq!(
            AttemptLimit::parse("3", DEFAULT_ACCOUNT_LIMIT),
            AttemptLimit { max: 3, minutes: 1 }
        );
        assert_eq!(
            AttemptLimit::parse("0,-4", DEFAULT_ACCOUNT_LIMIT),
            AttemptLimit { max: 1, minutes: 1 }
        );
        assert_eq!(AttemptLimit::parse("abc", DEFAULT_IP_LIMIT), DEFAULT_IP_LIMIT);
        assert_eq!(AttemptLimit::parse("", DEFAULT_IP_LIMIT), DEFAULT_IP_LIMIT);
    }

    #[test]
    fn the_subject_is_the_account_when_known_else_the_normalized_name() {
        assert_eq!(subject(Some("AU-1"), "Admin"), "id:AU-1");
        assert_eq!(subject(None, "  Admin "), "name:admin");
        assert_eq!(subject(Some(""), "Admin"), "name:admin");
    }

    #[test]
    fn keys_separate_audiences_and_clients() {
        assert_ne!(
            account_key("admin", "id:1", "1.1.1.1"),
            account_key("customer", "id:1", "1.1.1.1")
        );
        assert_ne!(ip_key("admin", "1.1.1.1"), ip_key("admin", "2.2.2.2"));
        assert_eq!(ip_key("admin", "1.1.1.1"), "gp247-login-ip|admin|1.1.1.1");
        assert_ne!(
            account_total_key("admin", "id:1"),
            account_total_key("customer", "id:1")
        );
    }

    #[test]
    fn ipv6_clients_count_per_64_block_and_mapped_ipv4_as_ipv4() {
        assert_eq!(client("2001:db8:1:2:aaaa::1"), "2001:db8:1:2::/64");
        assert_eq!(client("2001:db8:1:2:ffff:ffff:ffff:ffff"), client("2001:db8:1:2::9"));
        assert_ne!(client("2001:db8:1:3::1"), client("2001:db8:1:2::1"));
        assert_eq!(client("::ffff:203.0.113.7"), "203.0.113.7");
        assert_eq!(client("203.0.113.7"), "203.0.113.7");
        assert_eq!(client("not-an-ip"), "not-an-ip");
        assert_eq!(
            ip_key("admin", "2001:db8:1:2::5"),
            ip_key("admin", "2001:db8:1:2:dead::beef")
        );
    }
}
