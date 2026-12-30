//! Versioned runtime cache (ADR-compat-foundation-versioned-runtime-cache): every memoized group carries a
//! version shared across processes; a process re-reads the version at most every `interval_ms` and reloads the
//! group when the version moved.
//!
//! The version lives in the framework cache and the time comes from `laravel::now()`. The refresh rules are
//! kept apart from that I/O (`VersionedMemo::get_with`) so they are unit-tested without an application.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-worker-runtime-refresh
// @aidlc-adr ADR-compat-foundation-versioned-runtime-cache
// @aidlc-adr ADR-compat-foundation-framework-first

use std::future::Future;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use laravel::cache;

use crate::kernel::{DomainError, StoreId};

/// Default interval between two version checks of the same group.
pub const DEFAULT_CHECK_INTERVAL_MS: u64 = 1000;

/// Prefix of the shared version keys in the framework cache (`gp247:version:<group>`).
const VERSION_KEY_PREFIX: &str = "gp247:version:";

/// Lifetime of a version key; refreshed by every bump, far longer than any memo stays in a process.
const VERSION_TTL: Duration = Duration::from_secs(400 * 24 * 3600);

/// Shared version counter per cache group, kept in the default cache store so every process reads the same number. That
/// store must never bring an old value back (ADR-installer-deploy-redis-optional-at-runtime).
///
/// AI-DLC: unit compat-foundation · story US-CMP-worker-runtime-refresh
#[derive(Debug, Default, Clone, Copy)]
pub struct CacheStoreVersion;

impl CacheStoreVersion {
    /// Current version of `group` (0 when never bumped).
    ///
    /// Errors: [`DomainError`] when the cache cannot be read.
    pub async fn current(&self, group: &str) -> Result<u64, DomainError> {
        let value: Option<i64> = cache::get(&version_key(group))
            .await
            .map_err(|e| unavailable("cache version", &e))?;
        Ok(value.and_then(|v| u64::try_from(v).ok()).unwrap_or(0))
    }

    /// Version of `group` like [`current`](Self::current), given one first when it has none: a new site before its first
    /// change, or one whose cache was cleared. Asked once in a request, a job or a command, however many pieces of content
    /// depend on it; a change made on the way is seen.
    ///
    /// Errors: [`DomainError`] when the cache cannot be read or written.
    pub async fn current_or_start(&self, group: &str) -> Result<u64, DomainError> {
        let known: Option<i64> = async { cache::memo()?.get(&version_key(group)).await }
            .await
            .map_err(|e| unavailable("cache version", &e))?;
        match known.and_then(|version| u64::try_from(version).ok()).unwrap_or(0) {
            0 => {
                // WHY read again: when two processes start the version at once, both must use the one that was kept.
                self.start(group).await?;
                self.current(group).await
            }
            version => Ok(version),
        }
    }

    /// Gives `group` the current time in milliseconds as its version unless it has one; returns the time when it was used.
    async fn start(&self, group: &str) -> Result<Option<u64>, DomainError> {
        let start = i64::try_from(now_millis()).unwrap_or(i64::MAX);
        let started = cache::add(&version_key(group), start, VERSION_TTL)
            .await
            .map_err(|e| unavailable("cache version", &e))?;
        Ok(started.then(|| u64::try_from(start).unwrap_or(0)))
    }

    /// Moves the version of `group` to a value no process has memoized; call after the write committed.
    ///
    /// A missing key starts at the current time in milliseconds, so a cache that lost its keys never hands
    /// out a number a process already memoized.
    ///
    /// Errors: [`DomainError`] when the cache cannot be written.
    pub async fn bump(&self, group: &str) -> Result<u64, DomainError> {
        let key = version_key(group);
        let fail = |e: laravel::Error| unavailable("cache version", &e);
        if let Some(value) = cache::increment(&key, 1).await.map_err(fail)? {
            return Ok(u64::try_from(value).unwrap_or(0));
        }
        if let Some(started) = self.start(group).await? {
            return Ok(started);
        }
        // WHY: another process created the key between our increment and add; moving it once more is enough.
        let value = cache::increment_or_add(&key, 1, VERSION_TTL).await.map_err(fail)?;
        Ok(u64::try_from(value).unwrap_or(0))
    }
}

/// Cache key holding the version of `group`.
fn version_key(group: &str) -> String {
    format!("{VERSION_KEY_PREFIX}{group}")
}

/// Current framework time (`laravel::now()`, so test time travel applies) in milliseconds since the epoch.
///
/// AI-DLC: unit compat-foundation · story US-CMP-worker-runtime-refresh
pub(crate) fn now_millis() -> u64 {
    // WHY clamp: the framework clock never runs before 1970; a negative value would only mean a broken clock.
    u64::try_from(laravel::now().timestamp().as_millisecond()).unwrap_or(0)
}

/// The value of a refresh that did not degrade, or the error that made it degrade.
fn strict<T>((value, degraded): Served<T>) -> Result<T, DomainError> {
    match degraded {
        None => Ok(value),
        Some(error) => Err(error),
    }
}

/// Logs a framework failure and turns it into the [`DomainError`] the runtime caches degrade on.
pub(crate) fn unavailable(what: &'static str, error: &laravel::Error) -> DomainError {
    tracing::error!(%error, "{what} unavailable");
    DomainError::Conflict(format!("{what} unavailable"))
}

/// Cache group of a store's configuration rows.
pub fn config_group(store: &StoreId) -> String {
    format!("config:{store}")
}

/// A memoized value with the version it was loaded at and the last time that version was checked.
#[derive(Debug, Clone)]
pub struct Memo<T> {
    value: T,
    version: u64,
    checked_at_ms: u64,
    expired: bool,
}

impl<T: Clone> Memo<T> {
    /// Wraps a freshly loaded value.
    pub fn new(value: T, version: u64, now_ms: u64) -> Self {
        Self {
            value,
            version,
            checked_at_ms: now_ms,
            expired: false,
        }
    }

    /// True when the shared version should be read again.
    pub fn is_due(&self, now_ms: u64, interval_ms: u64) -> bool {
        self.expired || now_ms.saturating_sub(self.checked_at_ms) >= interval_ms
    }

    /// True when `version` differs from the one the value was loaded at (a reset counter also counts).
    pub fn is_stale(&self, version: u64) -> bool {
        version != self.version
    }

    /// Records that the version was checked (or that a check is under way).
    pub fn mark_checked(&mut self, now_ms: u64) {
        self.checked_at_ms = now_ms;
        self.expired = false;
    }

    /// Makes the next read check the shared version whatever the interval.
    pub fn expire(&mut self) {
        self.expired = true;
    }

    /// The memoized value.
    pub fn value(&self) -> T {
        self.value.clone()
    }
}

/// Value served by a refresh, plus the error to report when it is the previous value served after a failure.
type Served<T> = (T, Option<DomainError>);

/// One memoized group shared by every task of a process.
///
/// The first task that finds the memo due claims the check (by recording it) so concurrent tasks keep serving
/// the current value instead of all reading the version and reloading at once. When the version store or the
/// loader fails, the previous value is served and logged; only a cold memo propagates the error.
///
/// AI-DLC: unit compat-foundation · story US-CMP-worker-runtime-refresh
pub struct VersionedMemo<T> {
    interval_ms: u64,
    memo: Mutex<Option<Memo<T>>>,
}

impl<T: Clone + Send> VersionedMemo<T> {
    /// Empty memo checking the shared version at most every `interval_ms`.
    pub fn new(interval_ms: u64) -> Self {
        Self {
            interval_ms,
            memo: Mutex::new(None),
        }
    }

    /// Makes the next [`Self::get`] check the shared version at once, so the process that wrote a change
    /// serves it on its next request instead of after the interval (other processes still wait for theirs).
    pub fn expire(&self) {
        if let Some(memo) = self.lock().as_mut() {
            memo.expire();
        }
    }

    /// Forgets the value, so the next read loads it again whatever the version says.
    pub fn reset(&self) {
        *self.lock() = None;
    }

    /// Replaces the current value while keeping the shared version it is tied to, for a process that changed the
    /// underlying data but could not announce it (the version store failed): it serves the new value at once,
    /// other processes catch up at the next version change. Does nothing before the first load.
    pub fn replace(&self, value: T) {
        if let Some(memo) = self.lock().as_mut() {
            memo.value = value;
        }
    }

    /// Current value without checking anything; `None` before the first successful load.
    pub fn snapshot(&self) -> Option<T> {
        self.lock().as_ref().map(Memo::value)
    }

    /// Current value with the shared version it was loaded at, without checking anything; `None` before the
    /// first successful load. A URL naming that version always names exactly these values.
    pub fn versioned_snapshot(&self) -> Option<(T, u64)> {
        self.lock().as_ref().map(|memo| (memo.value(), memo.version))
    }

    /// Current value of `group`, reloaded with `load` when its shared version moved. A failed refresh that
    /// falls back to the previous value is logged (at most once per interval and group).
    ///
    /// Errors: the version store or `load` failed and no previous value exists.
    pub async fn get<F, Fut>(&self, group: &str, load: F) -> Result<T, DomainError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, DomainError>>,
    {
        let (value, degraded) = self
            .get_with(now_millis(), || CacheStoreVersion.current(group), load)
            .await?;
        if let Some(error) = degraded {
            tracing::warn!(cache_group = group, %error, "cannot refresh runtime cache; serving the previous values");
        }
        Ok(value)
    }

    /// Like [`Self::get`], but a failed refresh is an error instead of the previous value, so a caller that must
    /// not serve stale data (permissions) can fall back to the source itself. Within the check interval the
    /// memo is still served without checking.
    ///
    /// Errors: the version store or `load` failed.
    pub async fn get_strict<F, Fut>(&self, group: &str, load: F) -> Result<T, DomainError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, DomainError>>,
    {
        self.get_strict_with(now_millis(), || CacheStoreVersion.current(group), load)
            .await
    }

    /// [`Self::get_strict`] with the clock and the version reader given. A failed refresh also expires the memo,
    /// so the callers after this one check again instead of being served the old value until the next interval.
    ///
    /// Errors: `read_version` or `load` failed.
    pub async fn get_strict_with<R, RFut, F, Fut>(
        &self,
        now_ms: u64,
        read_version: R,
        load: F,
    ) -> Result<T, DomainError>
    where
        R: FnOnce() -> RFut,
        RFut: Future<Output = Result<u64, DomainError>>,
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, DomainError>>,
    {
        let result = match self.get_with(now_ms, read_version, load).await {
            Ok(served) => strict(served),
            Err(error) => Err(error),
        };
        if result.is_err() {
            self.expire();
        }
        result
    }

    /// Refresh rules of [`Self::get`] at `now_ms`, with the shared version read by `read_version`.
    ///
    /// Errors: `read_version` or `load` failed and no previous value exists.
    async fn get_with<R, RFut, F, Fut>(&self, now_ms: u64, read_version: R, load: F) -> Result<Served<T>, DomainError>
    where
        R: FnOnce() -> RFut,
        RFut: Future<Output = Result<u64, DomainError>>,
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, DomainError>>,
    {
        let previous = {
            let mut guard = self.lock();
            match guard.as_mut() {
                Some(memo) if !memo.is_due(now_ms, self.interval_ms) => return Ok((memo.value(), None)),
                Some(memo) => {
                    // WHY: claiming the check before awaiting keeps concurrent tasks on the current value.
                    memo.mark_checked(now_ms);
                    Some((memo.value(), memo.version))
                }
                None => None,
            }
        };
        let version = match read_version().await {
            Ok(version) => version,
            Err(error) => return Self::degrade(previous, error),
        };
        if let Some((value, loaded_at)) = &previous
            && *loaded_at == version
        {
            return Ok((value.clone(), None));
        }
        match load().await {
            Ok(value) => {
                *self.lock() = Some(Memo::new(value.clone(), version, now_ms));
                Ok((value, None))
            }
            Err(error) => Self::degrade(previous, error),
        }
    }

    /// The previous value with the error to report, or the error itself when nothing was loaded yet.
    fn degrade(previous: Option<(T, u64)>, error: DomainError) -> Result<Served<T>, DomainError> {
        match previous {
            Some((value, _)) => Ok((value, Some(error))),
            None => Err(error),
        }
    }

    /// Locks the memo; a panic in another task never poisons it for good.
    fn lock(&self) -> MutexGuard<'_, Option<Memo<T>>> {
        self.memo.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_versioned_snapshot_names_the_version_its_value_was_loaded_at() {
        let memo = VersionedMemo::new(1_000);
        assert!(memo.versioned_snapshot().is_none());
        block_on(memo.get_with(0, || async { Ok(7) }, || async { Ok("loaded") })).unwrap();
        assert_eq!(memo.versioned_snapshot(), Some(("loaded", 7)));
    }

    #[test]
    fn a_memo_is_rechecked_only_after_the_interval_and_reloaded_only_when_the_version_moved() {
        let mut memo = Memo::new("a", 3, 10_000);
        assert!(!memo.is_due(10_999, 1000));
        assert!(memo.is_due(11_000, 1000));
        assert!(!memo.is_stale(3));
        assert!(memo.is_stale(4));
        assert!(memo.is_stale(0), "a counter reset must force a reload");
        memo.mark_checked(11_000);
        assert!(!memo.is_due(11_500, 1000));
        assert_eq!(memo.value(), "a");
        assert!(Memo::new((), 0, 5).is_due(0, 0));
    }

    #[test]
    fn an_expired_memo_rechecks_the_version_on_the_next_read() {
        let memo = VersionedMemo::new(60_000);
        let loaded = block_on(memo.get_with(1_000, || async { Ok(1) }, || async { Ok("old") })).unwrap();
        assert_eq!(loaded, ("old", None));
        let cached = block_on(memo.get_with(2_000, || async { Ok(2) }, || async { Ok("new") })).unwrap();
        assert_eq!(cached.0, "old", "within the interval the version is not read");
        memo.expire();
        let fresh = block_on(memo.get_with(2_001, || async { Ok(2) }, || async { Ok("new") })).unwrap();
        assert_eq!(fresh.0, "new");
        VersionedMemo::<u8>::new(1).expire();
    }

    #[test]
    fn a_strict_read_refuses_a_degraded_refresh() {
        assert_eq!(strict(("fresh", None)), Ok("fresh"));
        let error = DomainError::Conflict("cache version unavailable".into());
        assert_eq!(strict(("stale", Some(error.clone()))), Err(error));
    }

    #[test]
    fn after_a_failed_strict_refresh_no_caller_is_served_the_old_value() {
        let memo = VersionedMemo::new(1_000);
        let loaded = block_on(memo.get_strict_with(0, || async { Ok(1) }, || async { Ok("old") }));
        assert_eq!(loaded, Ok("old"));
        let down = || async { Err(DomainError::Conflict("cache version unavailable".into())) };
        assert!(block_on(memo.get_strict_with(1_000, down, || async { Ok("new") })).is_err());
        assert!(
            block_on(memo.get_strict_with(1_001, down, || async { Ok("new") })).is_err(),
            "within the interval the version is checked again, not the old value served"
        );
        let back = block_on(memo.get_strict_with(1_002, || async { Ok(2) }, || async { Ok("new") }));
        assert_eq!(back, Ok("new"));
        memo.reset();
        assert!(memo.snapshot().is_none(), "a reset memo loads again on the next read");
    }

    #[test]
    fn a_strict_read_whose_load_fails_returns_the_error_and_keeps_nothing() {
        let memo: VersionedMemo<&str> = VersionedMemo::new(1_000);
        let error = DomainError::Conflict("database unavailable".into());
        let failed = block_on(memo.get_strict_with(
            0,
            || async { Ok(1) },
            || async { Err(DomainError::Conflict("database unavailable".into())) },
        ));
        assert_eq!(failed, Err(error));
        assert!(memo.snapshot().is_none());
    }

    #[test]
    fn a_replaced_value_is_served_until_the_shared_version_moves() {
        let memo = VersionedMemo::new(0);
        VersionedMemo::<&str>::new(0).replace("ignored before the first load");
        block_on(memo.get_with(0, || async { Ok(1) }, || async { Ok("old") })).unwrap();
        memo.replace("local");
        let same = block_on(memo.get_with(10, || async { Ok(1) }, || async { Ok("reloaded") })).unwrap();
        assert_eq!(same.0, "local");
        let moved = block_on(memo.get_with(20, || async { Ok(2) }, || async { Ok("reloaded") })).unwrap();
        assert_eq!(moved.0, "reloaded");
    }

    #[test]
    fn config_groups_are_per_store() {
        assert_eq!(config_group(&StoreId::root()), "config:1");
        assert_ne!(config_group(&StoreId::root()), config_group(&StoreId::global()));
    }

    /// Drives a future that never actually waits (every future below is ready at once); a future that
    /// would wait fails the test instead of hanging it.
    fn block_on<F: Future>(future: F) -> F::Output {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        match std::pin::pin!(future).poll(&mut context) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("the future waited; these tests only use ready futures"),
        }
    }

    /// Shared version as other processes move it; `None` while reading it fails.
    struct Version(Mutex<Option<u64>>);

    impl Version {
        /// Version 0, readable.
        fn new() -> Self {
            Self(Mutex::new(Some(0)))
        }

        /// Another process announces a change.
        fn bump(&self) {
            let mut version = self.0.lock().unwrap();
            *version = version.map(|n| n + 1);
        }

        /// Makes reading fail (or work again at the version it had).
        fn fail(&self, failing: bool, at: u64) {
            *self.0.lock().unwrap() = (!failing).then_some(at);
        }

        /// Reads the version.
        async fn read(&self) -> Result<u64, DomainError> {
            (*self.0.lock().unwrap()).ok_or_else(|| DomainError::Conflict("version store down".into()))
        }
    }

    /// Loads `value`, counting the calls.
    async fn load(calls: &AtomicUsize, value: Result<u32, DomainError>) -> Result<u32, DomainError> {
        calls.fetch_add(1, Ordering::SeqCst);
        value
    }

    #[test]
    fn the_value_is_reloaded_only_when_the_version_moved_after_the_interval() {
        let (version, calls) = (Version::new(), AtomicUsize::new(0));
        let memo = VersionedMemo::new(1000);
        assert_eq!(memo.snapshot(), None);
        let get = |now, value| {
            block_on(memo.get_with(now, || version.read(), || load(&calls, Ok(value))))
                .unwrap()
                .0
        };
        assert_eq!(get(0, 1), 1);
        assert_eq!(get(500, 2), 1, "inside the interval nothing is read");
        assert_eq!(get(1000, 2), 1, "same version: no reload");
        version.bump();
        assert_eq!(get(1500, 3), 1, "the check was recorded at 1000");
        assert_eq!(get(2000, 3), 3);
        assert_eq!((calls.load(Ordering::SeqCst), memo.snapshot()), (2, Some(3)));
    }

    #[test]
    fn a_failing_version_store_or_loader_serves_the_previous_value_and_reports_once_per_interval() {
        let (version, calls, reports) = (Version::new(), AtomicUsize::new(0), AtomicUsize::new(0));
        let memo = VersionedMemo::new(1000);
        let get = |now, value| {
            block_on(memo.get_with(now, || version.read(), || load(&calls, value))).map(|(value, degraded)| {
                if degraded.is_some() {
                    reports.fetch_add(1, Ordering::SeqCst);
                }
                value
            })
        };
        let down = || Err(DomainError::Conflict("down".into()));
        assert!(get(0, down()).is_err(), "a cold memo propagates the failure");
        assert_eq!(get(0, Ok(7)).unwrap(), 7);

        version.fail(true, 0);
        assert_eq!(get(1000, Ok(8)).unwrap(), 7);
        assert_eq!(get(1500, Ok(8)).unwrap(), 7, "backs off for one interval");
        assert_eq!(reports.load(Ordering::SeqCst), 1);

        version.fail(false, 0);
        version.bump();
        assert_eq!(
            get(2000, down()).unwrap(),
            7,
            "a failed reload keeps the previous value"
        );
        assert_eq!(get(3000, Ok(9)).unwrap(), 9);
        assert_eq!(reports.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_concurrent_task_keeps_the_current_value_while_another_checks() {
        let (version, calls) = (Version::new(), AtomicUsize::new(0));
        let memo = VersionedMemo::new(1000);
        block_on(memo.get_with(0, || version.read(), || load(&calls, Ok(1)))).unwrap();
        version.bump();
        let nested = block_on(memo.get_with(
            1000,
            || version.read(),
            || async {
                // WHY: runs while the outer task holds the claimed check, like a second request would.
                let inner = memo.get_with(1000, || version.read(), || load(&calls, Ok(99))).await;
                assert_eq!(inner.unwrap().0, 1, "the second task serves the current value");
                load(&calls, Ok(2)).await
            },
        ));
        assert_eq!(nested.unwrap().0, 2);
        assert_eq!(calls.load(Ordering::SeqCst), 2, "only one reload for both tasks");
    }
}
