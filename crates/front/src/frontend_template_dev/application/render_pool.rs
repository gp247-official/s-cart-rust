//! The threads theme renders run on: a fixed pool with large stacks and a bounded queue, apart from the runtime's
//! blocking pool. A render that runs away (native work fuel does not count) holds only one of these threads, so the
//! rest of the server — file I/O, admin, API — keeps working, and a full pool answers at once instead of queueing.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-theme-sandbox-engine

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use super::theme_engine::RenderError;

/// Stack of each render thread (64 MB of address space, committed only as used): deep values built within the
/// fuel limit print and drop without overflowing.
pub const RENDER_STACK_BYTES: usize = 64 * 1024 * 1024;
/// Queued renders allowed per thread before new renders are refused as busy.
pub const QUEUE_PER_WORKER: usize = 64;

type Job = Box<dyn FnOnce() + Send + 'static>;

/// A fixed pool of render threads.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub struct RenderPool {
    sender: SyncSender<Job>,
    workers: usize,
}

impl std::fmt::Debug for RenderPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderPool")
            .field("workers", &self.workers)
            .finish_non_exhaustive()
    }
}

impl RenderPool {
    /// Starts `workers` render threads (`0` = one per CPU). Threads stop when the pool is dropped.
    pub fn new(workers: usize) -> Self {
        let wanted = if workers == 0 {
            std::thread::available_parallelism().map_or(2, usize::from)
        } else {
            workers
        };
        let (sender, receiver) = sync_channel::<Job>(wanted.saturating_mul(QUEUE_PER_WORKER));
        let receiver = Arc::new(Mutex::new(receiver));
        let mut started = 0;
        for index in 0..wanted {
            let receiver = receiver.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("gp247-theme-render-{index}"))
                .stack_size(RENDER_STACK_BYTES)
                .spawn(move || work(&receiver));
            match spawned {
                Ok(_) => started += 1,
                Err(error) => tracing::error!(%error, "a theme render thread could not start"),
            }
        }
        Self {
            sender,
            workers: started,
        }
    }

    /// Number of running render threads.
    pub fn workers(&self) -> usize {
        self.workers
    }

    /// Runs `render` on a render thread inside the caller's application context, waiting at most `timeout`. A
    /// render the caller stopped waiting for keeps its thread until the fuel limit or its native work ends.
    ///
    /// # Errors
    ///
    /// The render's own error; [`RenderError::Timeout`]; [`RenderError::Busy`] when every thread and queue slot is
    /// taken; [`RenderError::Aborted`] when the render panicked or no thread runs.
    pub async fn run<T, F>(&self, name: &str, timeout: Duration, render: F) -> Result<T, RenderError>
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T, RenderError> + Send + 'static,
    {
        if self.workers == 0 {
            return Err(RenderError::Aborted(name.to_string()));
        }
        let (reply, answer) = tokio::sync::oneshot::channel();
        let context = laravel::context::Context::current();
        let span = tracing::Span::current();
        let handle = tokio::runtime::Handle::current();
        let job: Job = Box::new(move || {
            if reply.is_closed() {
                // WHY: the caller already timed out; do not spend a thread on a page nobody will receive.
                return;
            }
            let _entered = span.enter();
            let result = match context {
                // WHY: URL helpers read the application context, a task-local this thread does not inherit.
                Some(context) => handle.block_on(context.scope(async move { render() })),
                None => render(),
            };
            // WHY: a closed reply only means the caller stopped waiting; there is no one left to tell.
            let _ = reply.send(result);
        });
        match self.sender.try_send(job) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => return Err(RenderError::Busy(name.to_string())),
            Err(TrySendError::Disconnected(_)) => return Err(RenderError::Aborted(name.to_string())),
        }
        match tokio::time::timeout(timeout, answer).await {
            Err(_) => Err(RenderError::Timeout(name.to_string())),
            Ok(Err(_)) => Err(RenderError::Aborted(name.to_string())),
            Ok(Ok(result)) => result,
        }
    }
}

/// Loop of one render thread: run jobs until the pool is dropped; a panicking job does not end the thread.
fn work(receiver: &Mutex<Receiver<Job>>) {
    loop {
        let job = receiver.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(job) = job else {
            return;
        };
        if catch_unwind(AssertUnwindSafe(job)).is_err() {
            tracing::error!("a theme render panicked");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn renders_run_and_time_out() {
        let pool = RenderPool::new(1);
        let slow = pool
            .run("slow.html", Duration::from_millis(20), || {
                std::thread::sleep(Duration::from_millis(300));
                Ok(String::new())
            })
            .await;
        assert_eq!(slow, Err(RenderError::Timeout("slow.html".into())));
        let fast = pool
            .run("fast.html", Duration::from_secs(5), || Ok("done".to_string()))
            .await;
        assert_eq!(fast.unwrap(), "done");
    }

    #[tokio::test]
    async fn a_panicking_render_does_not_stop_its_thread() {
        let pool = RenderPool::new(1);
        let failed = pool
            .run::<String, _>("boom.html", Duration::from_secs(5), || panic!("boom"))
            .await;
        assert_eq!(failed, Err(RenderError::Aborted("boom.html".into())));
        let next = pool.run("next.html", Duration::from_secs(5), || Ok(1)).await;
        assert_eq!(next.unwrap(), 1);
    }

    #[tokio::test]
    async fn a_full_pool_answers_busy_at_once() {
        let pool = RenderPool::new(1);
        let (started, running) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let mut blocker = Box::pin(pool.run("block.html", Duration::from_secs(10), move || {
            let _ = started.send(());
            let _ = wait.recv();
            Ok(())
        }));
        // WHY: until the only thread has taken this render it still fills a queue slot, and a slow machine may need a while.
        tokio::select! {
            ended = &mut blocker => panic!("the thread was not held: {ended:?}"),
            taken = running => taken.unwrap(),
        }
        let mut queued = Vec::new();
        for _ in 0..QUEUE_PER_WORKER {
            let mut render = Box::pin(pool.run("queued.html", Duration::from_secs(10), || Ok(())));
            // WHY: a render joins the queue when it is first polled; a zero timeout polls it exactly once.
            assert!(tokio::time::timeout(Duration::ZERO, &mut render).await.is_err());
            queued.push(render);
        }
        let busy = pool.run("more.html", Duration::from_secs(1), || Ok(())).await;
        assert_eq!(busy, Err(RenderError::Busy("more.html".into())));
        release.send(()).unwrap();
        assert!(blocker.await.is_ok());
        for render in queued {
            assert!(render.await.is_ok());
        }
    }

    #[tokio::test]
    async fn render_threads_have_room_for_deep_recursion() {
        /// Uses about `depth` KB of stack.
        fn recurse(depth: usize) -> usize {
            let frame = [depth as u8; 1024];
            if depth == 0 {
                return usize::from(frame[0]);
            }
            recurse(depth - 1) + usize::from(std::hint::black_box(frame)[1])
        }
        let pool = RenderPool::new(1);
        // WHY 16 MB: eight times a default 2 MB thread stack.
        let result = pool
            .run("deep.html", Duration::from_secs(10), || Ok(recurse(16 * 1024)))
            .await;
        assert!(result.is_ok(), "{result:?}");
    }
}
