//! Counts what each caller did this minute, in the memory of the process. A counter in the shared cache is a row written,
//! and waited for, with every request; for limits that every page passes that costs more than the work they guard. Each web
//! process counts for itself, so a site with several lets a caller do the limit in each of them.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-visitor-session-limit
// @aidlc-story US-CMP-api-throttle-per-account
// @aidlc-adr ADR-compat-foundation-visitor-session-limit

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, PoisonError};

/// Seconds of a minute.
const MINUTE: i64 = 60;

/// Counts per caller within a minute.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-throttle-per-account
#[derive(Debug)]
pub struct MinuteCounter<K> {
    most_callers: usize,
    window: Mutex<Window<K>>,
}

/// The minute being counted.
#[derive(Debug)]
struct Window<K> {
    minute: i64,
    counts: HashMap<K, u32>,
}

impl<K: Eq + Hash> MinuteCounter<K> {
    /// A counter of at most `most_callers` callers a minute. Beyond them the minute is a flood from everywhere: no unseen
    /// caller is let in, so the list does not grow without end.
    pub fn new(most_callers: usize) -> Self {
        Self {
            most_callers,
            window: Mutex::new(Window {
                minute: i64::MIN,
                counts: HashMap::new(),
            }),
        }
    }

    /// Whether `caller` was counted `limit` times this minute already. One that is not on the list was not.
    pub fn reached(&self, caller: &K, limit: u32, second: i64) -> bool {
        let window = self.window.lock().unwrap_or_else(PoisonError::into_inner);
        window.minute == second.div_euclid(MINUTE) && window.counts.get(caller).is_some_and(|count| *count >= limit)
    }

    /// Counts `caller` at `second` (Unix time) when it did less than `limit` times this minute, and tells how many times are
    /// left; `None` when it may not.
    pub fn take(&self, caller: K, limit: u32, second: i64) -> Option<u32> {
        let minute = second.div_euclid(MINUTE);
        // WHY not fail: a poisoned lock only means another request panicked; the counts are still counts.
        let mut window = self.window.lock().unwrap_or_else(PoisonError::into_inner);
        if window.minute != minute {
            *window = Window {
                minute,
                counts: HashMap::new(),
            };
        }
        let full = window.counts.len() >= self.most_callers;
        let taken = window.counts.get(&caller).copied();
        let count = match taken {
            None if full => return None,
            taken => taken.unwrap_or(0),
        };
        if count >= limit {
            return None;
        }
        window.counts.insert(caller, count + 1);
        Some(limit - count - 1)
    }
}

/// Seconds from `second` until the counts start afresh, at least one.
pub fn until_next_minute(second: i64) -> i64 {
    MINUTE - second.rem_euclid(MINUTE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caller_has_its_count_until_the_minute_ends() {
        let counter = MinuteCounter::new(10);
        assert_eq!(counter.take("a", 2, 600), Some(1));
        assert_eq!(counter.take("a", 2, 659), Some(0));
        assert_eq!(counter.take("a", 2, 659), None);
        assert!(counter.reached(&"a", 2, 659) && !counter.reached(&"b", 2, 659) && !counter.reached(&"a", 2, 660));
        assert_eq!(counter.take("b", 2, 659), Some(1), "another caller");
        assert_eq!(counter.take("a", 2, 660), Some(1), "the next minute");
        assert_eq!((until_next_minute(600), until_next_minute(659)), (60, 1));
    }

    #[test]
    fn a_flood_from_everywhere_is_bounded() {
        let counter = MinuteCounter::new(2);
        assert!(counter.take(1, 5, 0).is_some() && counter.take(2, 5, 0).is_some());
        assert_eq!(counter.take(3, 5, 0), None, "an unseen caller");
        assert!(counter.take(1, 5, 0).is_some(), "one already counted");
    }
}
