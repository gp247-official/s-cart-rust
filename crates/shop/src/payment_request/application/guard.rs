//! Runs plugin code (purpose owners, gateways) so a panic becomes an error of that call instead of failing the request
//! or the worker.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-purpose-registry
// @aidlc-adr ADR-payment-request-movement-seam

use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::task::{Context, Poll};

/// The plugin code panicked.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("plugin code panicked")]
pub struct Panicked;

/// Polls a future, turning a panic into [`Panicked`].
struct CatchPanic<F> {
    inner: Pin<Box<F>>,
}

impl<F: Future> Future for CatchPanic<F> {
    type Output = Result<F::Output, Panicked>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // WHY: the plugin future is dropped right after a panic and never polled again, so unwind safety holds.
        match catch_unwind(AssertUnwindSafe(|| self.inner.as_mut().poll(cx))) {
            Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
            Ok(Poll::Pending) => Poll::Pending,
            Err(_) => Poll::Ready(Err(Panicked)),
        }
    }
}

/// Awaits `future`; [`Panicked`] when it panicked. Runs on the current task, so its queries join an open transaction
/// (`task::spawn` would not).
///
/// # Errors
///
/// [`Panicked`] when the future panicked.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
pub async fn guarded<F: Future>(future: F) -> Result<F::Output, Panicked> {
    CatchPanic {
        inner: Box::pin(future),
    }
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[laravel::test]
    async fn a_panic_becomes_an_error_and_a_value_passes() {
        assert_eq!(guarded(async { 7 }).await, Ok(7));
        let failed = guarded(async {
            if std::hint::black_box(true) {
                panic!("plugin bug");
            }
            1
        })
        .await;
        assert_eq!(failed, Err(Panicked));
    }
}
