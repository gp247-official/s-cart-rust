//! When a delivery is tried again and when a webhook is switched off.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-webhook-delivery

/// Minutes to wait after each failed try; the try after the last one is the final one.
pub const RETRY_MINUTES: [i64; 5] = [1, 5, 30, 120, 720];
/// Tries of one delivery.
pub const MAX_TRIES: i16 = 6;
/// Failed tries in a row, over all deliveries of a webhook, after which it is switched off.
pub const DISABLE_AFTER: i32 = 50;
/// Minutes after which a final try nobody finished (the worker died) counts as failed.
const ABANDONED_AFTER: i64 = 5;

/// Minutes until a delivery that starts its try number `attempt` (from 1) is looked at again, unless it succeeds.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-delivery
pub fn minutes_after(attempt: i16) -> i64 {
    usize::try_from(attempt - 1)
        .ok()
        .and_then(|index| RETRY_MINUTES.get(index).copied())
        .unwrap_or(ABANDONED_AFTER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_try_but_the_last_waits_longer_than_the_one_before() {
        let waits: Vec<i64> = (1..MAX_TRIES).map(minutes_after).collect();
        assert_eq!(waits, RETRY_MINUTES);
        assert_eq!(minutes_after(MAX_TRIES), ABANDONED_AFTER);
        assert_eq!(minutes_after(0), ABANDONED_AFTER);
    }
}
