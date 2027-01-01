//! The time as the tables keep it: UTC, whole seconds.
// @aidlc-unit api-sync

use laravel::time::civil::DateTime;

/// Now. Cut to the second, not rounded: the database would round half a second up, and what is due now would be due later.
pub fn stamp() -> DateTime {
    let now = laravel::now().datetime();
    now.with().subsec_nanosecond(0).build().unwrap_or(now)
}

/// `at` as the API writes a moment.
pub fn written(at: DateTime) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}
