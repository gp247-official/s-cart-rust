//! Assessment of the cache store a VPS install runs on (`cache_store` doctor line).
// @aidlc-unit system-cli
// @aidlc-story US-CLI-doctor-cache-store

use super::health::{HealthLevel, HealthReport};

/// Expired rows in the `database` store above which the doctor asks for a prune.
pub const EXPIRED_ROWS_WARNING: u64 = 10_000;

/// Stores that keep values per process (or not at all): workers and web processes stop seeing each other's
/// cache, so configuration changes and locks no longer reach every process.
const UNSHARED_STORES: [&str; 2] = ["memory", "discard"];

/// Health of cache store `driver`; `expired_rows` is the count of expired rows when the store is `database`.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-cache-store
pub fn assess_cache_store(driver: &str, expired_rows: Option<u64>) -> HealthReport {
    let driver = driver.trim().to_ascii_lowercase();
    if UNSHARED_STORES.contains(&driver.as_str()) {
        return HealthReport::new(
            HealthLevel::Critical,
            format!(
                "CACHE_STORE={driver} is not shared between processes; set CACHE_STORE=database so \
                 every web process and worker sees the same cache"
            ),
        )
        .with_notice("admin.alerts.cache_store_volatile", &[]);
    }
    if driver == "failover" {
        return HealthReport::new(
            HealthLevel::Warning,
            "CACHE_STORE=failover brings old values back after an outage: locks, sign-in counters and password links; set \
             CACHE_STORE=database, and GP247_CONTENT_CACHE=redis to keep page content in Redis",
        )
        .with_notice("admin.alerts.cache_store_failover", &[]);
    }
    match (driver.as_str(), expired_rows) {
        ("database", Some(rows)) if rows > EXPIRED_ROWS_WARNING => HealthReport::new(
            HealthLevel::Warning,
            format!("database store: {rows} expired rows; run `cache:prune` to remove them now"),
        )
        .with_notice("admin.alerts.cache_store_backlog", &[("count", rows.to_string())]),
        ("database", Some(rows)) => HealthReport::new(HealthLevel::Ok, format!("database store, {rows} expired rows")),
        _ => HealthReport::new(HealthLevel::Ok, format!("{driver} store")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unshared_stores_are_critical_with_a_fix() {
        for driver in ["memory", "discard", " Memory "] {
            let report = assess_cache_store(driver, None);
            assert_eq!(report.level, HealthLevel::Critical, "{driver}");
            assert!(report.detail.contains("CACHE_STORE=database"), "{}", report.detail);
        }
    }

    #[test]
    fn the_database_store_reports_its_expired_rows() {
        let report = assess_cache_store("database", Some(12));
        assert_eq!(report.level, HealthLevel::Ok);
        assert!(report.detail.contains("12 expired rows"));
    }

    #[test]
    fn many_expired_rows_warn() {
        assert_eq!(
            assess_cache_store("database", Some(EXPIRED_ROWS_WARNING)).level,
            HealthLevel::Ok
        );
        assert_eq!(
            assess_cache_store("database", Some(EXPIRED_ROWS_WARNING + 1)).level,
            HealthLevel::Warning
        );
    }

    #[test]
    fn shared_stores_pass() {
        assert_eq!(assess_cache_store("redis", None).level, HealthLevel::Ok);
    }

    #[test]
    fn a_store_that_brings_old_values_back_warns() {
        let report = assess_cache_store("failover", None);
        assert_eq!(report.level, HealthLevel::Warning);
        assert!(report.detail.contains("GP247_CONTENT_CACHE=redis"), "{}", report.detail);
        assert_eq!(assess_cache_store("database", None).level, HealthLevel::Ok);
    }
}
