//! Action fences: vetoes a crate or plugin adds in front of every admin authorization, administrators included
//! (ADR-rbac-action-fence-seam). A fence can only say "no"; a fence that fails or panics says "no" too.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-action-fence-fail-closed
// @aidlc-adr ADR-rbac-action-fence-seam

use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use laravel::config::Config;

use crate::admin_shell::infrastructure::models::AdminUser;
use crate::rbac::domain::decision::{AccessRequest, Reason};

/// Future returned by [`ActionFence::veto`].
pub type FenceFuture<'a> = Pin<Box<dyn Future<Output = Result<Option<String>, laravel::Error>> + Send + 'a>>;

/// A veto on admin requests.
///
/// ```ignore
/// struct StoreFence;
/// impl ActionFence for StoreFence {
///     fn veto<'a>(&'a self, admin: &'a AdminUser, request: &'a AccessRequest<'a>) -> FenceFuture<'a> {
///         Box::pin(async move { Ok(outside_my_store(admin, request).then(|| "store".to_string())) })
///     }
/// }
/// ```
///
/// AI-DLC: unit rbac · story US-RBAC-action-fence-fail-closed
pub trait ActionFence: Send + Sync + 'static {
    /// `Ok(Some(reason))` refuses the request; `Ok(None)` has no opinion. An error refuses it too.
    fn veto<'a>(&'a self, admin: &'a AdminUser, request: &'a AccessRequest<'a>) -> FenceFuture<'a>;
}

/// Fences registered by every crate, in registration order; empty by default (no decision changes).
///
/// AI-DLC: unit rbac · story US-RBAC-action-fence-fail-closed
#[derive(Clone, Default)]
pub struct ActionFences(Vec<Arc<dyn ActionFence>>);

impl ActionFences {
    /// Adds a fence.
    pub fn push(&mut self, fence: Arc<dyn ActionFence>) -> &mut Self {
        self.0.push(fence);
        self
    }

    /// Runs every fence in order; the first veto, error or panic refuses the request.
    pub async fn veto(&self, admin: &AdminUser, request: &AccessRequest<'_>) -> Option<Reason> {
        for fence in &self.0 {
            // WHY: a fence may panic while building its future too, not only while it runs.
            let Ok(inner) = catch_unwind(AssertUnwindSafe(|| fence.veto(admin, request))) else {
                tracing::error!(admin = %admin.id, path = request.path, "action fence panicked; request refused");
                return Some(Reason::ActionFenceError);
            };
            match (CatchPanic { inner }).await {
                Ok(Ok(None)) => {}
                Ok(Ok(Some(reason))) => return Some(Reason::ActionFence(reason)),
                Ok(Err(error)) => {
                    tracing::error!(%error, admin = %admin.id, path = request.path, "action fence failed; request refused");
                    return Some(Reason::ActionFenceError);
                }
                Err(()) => {
                    tracing::error!(admin = %admin.id, path = request.path, "action fence panicked; request refused");
                    return Some(Reason::ActionFenceError);
                }
            }
        }
        None
    }
}

/// Fences of the application being configured; call it from a provider's `config` hook.
///
/// AI-DLC: unit rbac · story US-RBAC-action-fence-fail-closed
pub fn action_fences(config: &mut Config) -> &mut ActionFences {
    if config.get::<ActionFences>().is_none() {
        config.set(ActionFences::default());
    }
    config
        .get_mut::<ActionFences>()
        .expect("action fences were inserted just above")
}

/// Polls a future, turning a panic into `Err(())` so a broken fence refuses instead of failing the request.
struct CatchPanic<F> {
    inner: F,
}

impl<F: Future + Unpin> Future for CatchPanic<F> {
    type Output = Result<F::Output, ()>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // WHY: the fence's state is dropped right after a panic and never observed again, so unwind safety holds.
        match catch_unwind(AssertUnwindSafe(|| Pin::new(&mut self.inner).poll(cx))) {
            Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
            Ok(Poll::Pending) => Poll::Pending,
            Err(_) => Poll::Ready(Err(())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Waker;

    /// A future that is pending once, then ready (or panics when `panic` is set).
    struct Later {
        polled: bool,
        panic: bool,
    }

    impl Future for Later {
        type Output = u8;

        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u8> {
            if !self.polled {
                self.polled = true;
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            assert!(!self.panic, "fence bug");
            Poll::Ready(1)
        }
    }

    /// Polls `future` until it is ready, counting the polls.
    fn drive<F: Future + Unpin>(mut future: F) -> (F::Output, usize) {
        let mut cx = Context::from_waker(Waker::noop());
        for polls in 1..10 {
            if let Poll::Ready(value) = Pin::new(&mut future).poll(&mut cx) {
                return (value, polls);
            }
        }
        panic!("the future never finished");
    }

    #[test]
    fn a_waiting_fence_is_polled_until_it_answers_and_a_panic_becomes_a_refusal() {
        let ok = CatchPanic {
            inner: Later {
                polled: false,
                panic: false,
            },
        };
        assert_eq!(drive(ok), (Ok(1), 2));
        let broken = CatchPanic {
            inner: Later {
                polled: false,
                panic: true,
            },
        };
        assert_eq!(drive(broken), (Err(()), 2));
    }

    #[test]
    fn fences_added_from_several_hooks_are_kept_together() {
        struct Never;
        impl ActionFence for Never {
            fn veto<'a>(&'a self, _admin: &'a AdminUser, _request: &'a AccessRequest<'a>) -> FenceFuture<'a> {
                Box::pin(async { Ok(None) })
            }
        }
        let mut config = Config::default();
        action_fences(&mut config).push(Arc::new(Never));
        action_fences(&mut config).push(Arc::new(Never));
        assert_eq!(config.get::<ActionFences>().map(|fences| fences.0.len()), Some(2));
    }
}
