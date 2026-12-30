//! Fault isolation of provider calls (ADR-shop-shipping-rate-quote-and-snapshot §1): every call runs in its own task
//! under a time limit; a provider error, a panic or a timeout comes back as a [`ProviderError`] of that call only.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-checkout-rates
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-adr ADR-shop-shipping-rate-quote-and-snapshot

use std::future::Future;
use std::time::Duration;

use laravel::time::ExactDuration;

use crate::shop_shipping::contract::ProviderError;

/// Code of a call that took longer than its limit.
pub const TIMED_OUT: &str = "timeout";
/// Code of a call that panicked.
pub const PANICKED: &str = "unavailable";

/// Longest the shop waits for the tracking events of a shipment, in milliseconds.
const SYNC_LIMIT_MS: u64 = 10_500;

/// Largest head start of an external service's own time limit over the shop's, in milliseconds.
const HEAD_START_MS: u64 = 500;

/// Time an external service has to answer a call the shop waits `limit_ms` for: at most `most_ms` (what the shop gives
/// the operation by default), and always a fifth of `limit_ms` — up to [`HEAD_START_MS`] — less than the shop waits.
///
/// WHY shorter: a call cut off by [`guarded`] is dropped before the core counts it, so a carrier that hangs would never
/// be hidden by its circuit breaker.
pub(super) fn service_limit(limit_ms: u64, most_ms: u64) -> u64 {
    let head_start = (limit_ms / 5).min(HEAD_START_MS);
    most_ms.min(limit_ms.saturating_sub(head_start))
}

/// Time the shop waits for the tracking events of a shipment: long enough for the ten seconds the contract gives a
/// service, and never longer than the site owner lets a booking take.
pub(super) fn sync_limit() -> u64 {
    let booking = laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_booking_timeout_ms;
    booking.min(SYNC_LIMIT_MS)
}

/// Runs `future` in its own task for at most `limit_ms`; a timed-out task is aborted.
///
/// # Errors
///
/// The provider's error, or [`TIMED_OUT`] / [`PANICKED`].
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
pub async fn guarded<T, F>(limit_ms: u64, future: F) -> Result<T, ProviderError>
where
    T: Send + 'static,
    F: Future<Output = Result<T, ProviderError>> + Send + 'static,
{
    let limit = ExactDuration::from(Duration::from_millis(limit_ms.max(1)));
    let handle = laravel::task::spawn(future);
    let abort = handle.abort_handle();
    match laravel::task::timeout(limit, handle).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err(ProviderError::new(PANICKED, "the provider panicked")),
        Err(_) => {
            // WHY: a timed-out task keeps running when its handle is dropped; a hanging carrier would pile them up.
            abort.abort();
            Err(ProviderError::new(TIMED_OUT, "the provider did not answer in time"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_keeps_its_usual_time_under_the_default_limits_and_longer_ones() {
        assert_eq!(service_limit(5000, 4500), 4500);
        assert_eq!(service_limit(15_000, 14_000), 14_000);
        assert_eq!(service_limit(15_000, 10_000), 10_000);
        assert_eq!(service_limit(SYNC_LIMIT_MS, 10_000), 10_000);
        assert_eq!(service_limit(60_000, 4500), 4500);
    }

    #[test]
    fn a_service_runs_out_of_time_before_a_shop_that_waits_less() {
        assert_eq!(service_limit(4500, 4500), 4000);
        assert_eq!(service_limit(1500, 4500), 1200);
        assert_eq!(service_limit(100, 14_000), 80);
        assert_eq!(service_limit(0, 4500), 0);
    }
}
