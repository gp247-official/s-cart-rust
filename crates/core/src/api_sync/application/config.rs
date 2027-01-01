//! `GP247_API_EVENT_*` settings of the server, named as in S-Cart PHP.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-event-retention

use laravel::config::Section;

/// Longest time events are kept, in days.
const MAX_DAYS: i64 = 3650;
/// Longest time an event is held back, in seconds.
const MAX_SETTLE: i64 = 300;

/// Settings of the event log.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-retention
#[derive(Debug, Clone, Section)]
pub struct EventLogConfig {
    /// Days events and finished deliveries are kept.
    #[env("GP247_API_EVENT_DAYS", default = 30)]
    pub days: i64,
    /// Seconds an event, or a record just changed, waits before it is read: what is written at the same time can appear in the
    /// other order, and a reader who saw the later one first would never see the earlier one.
    #[env("GP247_API_EVENT_SETTLE_SECONDS", default = 5)]
    pub settle_seconds: i64,
}

impl EventLogConfig {
    /// Days events are kept, at least one.
    pub fn keep_days(&self) -> i64 {
        self.days.clamp(1, MAX_DAYS)
    }

    /// Seconds an event is held back.
    pub fn settle(&self) -> i64 {
        self.settle_seconds.clamp(0, MAX_SETTLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_out_of_reason_are_brought_back_into_it() {
        let odd = EventLogConfig {
            days: 0,
            settle_seconds: -4,
        };
        assert_eq!((odd.keep_days(), odd.settle()), (1, 0));
        let odd = EventLogConfig {
            days: i64::MAX,
            settle_seconds: i64::MAX,
        };
        assert_eq!((odd.keep_days(), odd.settle()), (MAX_DAYS, MAX_SETTLE));
    }
}
