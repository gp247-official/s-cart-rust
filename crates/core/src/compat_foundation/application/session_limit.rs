//! How many visitor sessions one address may start (ADR-compat-foundation-visitor-session-limit).
//!
//! A visitor who sends no cookie back gets a new session with every request, and sessions are rows of the database: one
//! machine asking on and on would fill the disk of the site. Past the limit the page is still answered, its session is
//! only not kept, so a search engine or a crowd behind one address is never turned away.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-visitor-session-limit
// @aidlc-adr ADR-compat-foundation-visitor-session-limit

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Mutex, PoisonError};

/// Networks counted within one minute. Beyond it the minute is a flood from everywhere, and no unseen network is let in,
/// so neither the disk nor this list grows without end.
const MAX_NETWORKS: usize = 50_000;

/// Counts the sessions each network started this minute, in the memory of the process: a counter in the shared cache
/// would write a row for every visitor, which is what the limit is there to prevent. Each web process counts for itself.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-visitor-session-limit
#[derive(Debug)]
pub struct NewSessions {
    per_minute: u32,
    window: Mutex<Window>,
}

/// The minute being counted.
#[derive(Debug, Default)]
struct Window {
    minute: i64,
    started: HashMap<IpAddr, u32>,
}

impl NewSessions {
    /// A counter letting each network start `per_minute` sessions; `0` counts nothing and lets every one in.
    pub fn new(per_minute: u32) -> Self {
        Self {
            per_minute,
            window: Mutex::default(),
        }
    }

    /// Whether a visitor at `ip` may start another session at `second` (Unix time), counting it when so.
    ///
    /// AI-DLC: unit compat-foundation · story US-compat-foundation-visitor-session-limit
    pub fn admits(&self, ip: IpAddr, second: i64) -> bool {
        if self.per_minute == 0 {
            return true;
        }
        let minute = second.div_euclid(60);
        // WHY not fail: a poisoned lock only means another request panicked; the counts are still counts.
        let mut window = self.window.lock().unwrap_or_else(PoisonError::into_inner);
        if window.minute != minute {
            *window = Window {
                minute,
                started: HashMap::new(),
            };
        }
        let network = network_of(ip);
        let full = window.started.len() >= MAX_NETWORKS;
        match window.started.get_mut(&network) {
            Some(count) if *count >= self.per_minute => false,
            Some(count) => {
                *count += 1;
                true
            }
            None if full => false,
            None => {
                window.started.insert(network, 1);
                true
            }
        }
    }
}

/// The visitor behind `ip`: an IPv4 address, or the `/64` network one IPv6 connection owns.
fn network_of(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => {
            let [a, b, c, d, ..] = v6.segments();
            IpAddr::V6(Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0))
        }
        v4 @ IpAddr::V4(_) => v4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn each_network_has_its_own_count_which_starts_afresh_every_minute() {
        let sessions = NewSessions::new(2);
        let taken = |address: &str, second| sessions.admits(ip(address), second);
        assert!(taken("192.0.2.1", 600) && taken("192.0.2.1", 601) && !taken("192.0.2.1", 602));
        assert!(taken("192.0.2.2", 602));
        assert!(!taken("::ffff:192.0.2.1", 603), "the same address written as IPv6");
        assert!(taken("2001:db8::1", 604) && taken("2001:db8::2", 604) && !taken("2001:db8::3", 604));
        assert!(taken("192.0.2.1", 660));
    }

    #[test]
    fn zero_turns_the_limit_off() {
        let sessions = NewSessions::new(0);
        assert!((0..1000).all(|_| sessions.admits(ip("192.0.2.1"), 0)));
    }

    #[test]
    fn a_flood_from_everywhere_is_bounded() {
        let sessions = NewSessions::new(5);
        for host in 0..u32::try_from(MAX_NETWORKS).unwrap() {
            assert!(sessions.admits(IpAddr::V4(host.into()), 0));
        }
        assert!(!sessions.admits(ip("203.0.113.1"), 1), "an unseen network");
        assert!(sessions.admits(IpAddr::V4(7.into()), 1), "one already counted");
        assert!(sessions.admits(ip("203.0.113.1"), 60), "the next minute");
    }
}
