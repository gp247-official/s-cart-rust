//! Tells the open pages of an administrator that something new is waiting. The database says what: a stream only ever
//! carries "changed", and the page then reads its notices with an ordinary request.
//!
//! While a page is open somewhere, the web server asks the database once a second for new rows, whatever the number of
//! pages; with none open it asks nothing.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

use std::collections::{HashMap, HashSet};
use std::future::poll_fn;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};
use std::time::Duration;

use laravel::db;

/// Seconds a row counts as recent: a row committed late has a smaller id than one already seen, and is still found.
const RECENT: i32 = 10;

/// How many streams a web server keeps, and for how long.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[derive(Debug, Clone, Copy)]
pub struct HubLimits {
    /// Streams of one administrator.
    pub per_admin: usize,
    /// Streams of everybody.
    pub total: usize,
    /// Time after which the server ends a stream; the browser opens another, which is authorized anew.
    pub lifetime: Duration,
}

impl Default for HubLimits {
    /// Three streams each, 200 in all, five minutes.
    fn default() -> Self {
        Self {
            per_admin: 3,
            total: 200,
            lifetime: Duration::from_secs(300),
        }
    }
}

/// Whether something new came, and the stream waiting for it.
#[derive(Debug, Default)]
struct Signal(Mutex<(bool, Option<Waker>)>);

impl Signal {
    /// Notes that something came and wakes the stream.
    fn raise(&self) {
        let waiting = {
            let mut state = lock(&self.0);
            state.0 = true;
            state.1.take()
        };
        if let Some(waker) = waiting {
            waker.wake();
        }
    }

    /// Waits until something came, and takes it. One stream waits on a signal at a time.
    async fn raised(&self) {
        poll_fn(|context| {
            let mut state = lock(&self.0);
            if std::mem::take(&mut state.0) {
                return Poll::Ready(());
            }
            state.1 = Some(context.waker().clone());
            Poll::Pending
        })
        .await;
    }
}

/// The open streams, by administrator.
type Listeners = HashMap<String, Vec<Arc<Signal>>>;

/// The streams open on this web server.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[derive(Debug, Clone, Default)]
pub struct NoticeHub {
    limits: HubLimits,
    listeners: Arc<Mutex<Listeners>>,
    /// Recent rows whose administrators were told.
    told: Arc<Mutex<HashSet<i64>>>,
    /// Whether the last look at the database failed.
    failing: Arc<AtomicBool>,
}

/// An open stream; dropping it closes it.
#[derive(Debug)]
pub struct Listening {
    admin: String,
    signal: Arc<Signal>,
    listeners: Arc<Mutex<Listeners>>,
}

/// A recent row.
#[derive(Debug, db::FromRow)]
struct Recent {
    id: i64,
    admin_id: Option<String>,
}

/// The content of `mutex`; nothing here can leave it half changed.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl NoticeHub {
    /// A hub with `limits`.
    pub fn new(limits: HubLimits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }

    /// The limits.
    pub const fn limits(&self) -> HubLimits {
        self.limits
    }

    /// Streams open now.
    pub fn open(&self) -> usize {
        lock(&self.listeners).values().map(Vec::len).sum()
    }

    /// Opens a stream for `admin`, or nothing when the administrator or the server has enough of them.
    ///
    /// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
    pub fn listen(&self, admin: &str) -> Option<Listening> {
        let mut listeners = lock(&self.listeners);
        let total: usize = listeners.values().map(Vec::len).sum();
        let own = listeners.get(admin).map_or(0, Vec::len);
        if total >= self.limits.total || own >= self.limits.per_admin {
            return None;
        }
        let signal = Arc::new(Signal::default());
        listeners
            .entry(admin.to_string())
            .or_default()
            .push(Arc::clone(&signal));
        Some(Listening {
            admin: admin.to_string(),
            signal,
            listeners: Arc::clone(&self.listeners),
        })
    }

    /// Tells the streams of `admin`.
    pub fn tell(&self, admin: &str) {
        for signal in lock(&self.listeners).get(admin).into_iter().flatten() {
            signal.raise();
        }
    }

    /// Tells every stream: what came while the database did not answer may be too old to be found.
    fn tell_everybody(&self) {
        for signal in lock(&self.listeners).values().flatten() {
            signal.raise();
        }
    }

    /// Looks for new rows and tells their administrators. Returns whether the database was asked at all.
    ///
    /// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
    pub async fn look(&self) -> bool {
        if self.open() == 0 {
            // WHY: whoever comes next reads the notices once connected, so there is nothing to remember.
            lock(&self.told).clear();
            return false;
        }
        match recent().await {
            Ok(rows) => {
                self.tell_new(&rows);
                if self.failing.swap(false, Ordering::Relaxed) {
                    self.tell_everybody();
                }
            }
            // WHY once: a database that is down would otherwise fill the log, a line a second.
            Err(error) if !self.failing.swap(true, Ordering::Relaxed) => {
                tracing::warn!(%error, "new notices cannot be looked up; open pages hear of them later");
            }
            Err(_) => {}
        }
        true
    }

    /// Tells the administrators of the `rows` not told yet, once each.
    fn tell_new(&self, rows: &[Recent]) {
        let mut told = lock(&self.told);
        let admins: HashSet<&str> = rows
            .iter()
            .filter(|row| !told.contains(&row.id))
            .filter_map(|row| row.admin_id.as_deref())
            .collect();
        for admin in admins {
            self.tell(admin);
        }
        *told = rows.iter().map(|row| row.id).collect();
    }
}

impl Listening {
    /// Waits for something new. What came since the last call counts, once.
    pub async fn changed(&self) {
        self.signal.raised().await;
    }
}

impl Drop for Listening {
    /// Forgets the stream.
    fn drop(&mut self) {
        let mut listeners = lock(&self.listeners);
        if let Some(own) = listeners.get_mut(&self.admin) {
            own.retain(|signal| !Arc::ptr_eq(signal, &self.signal));
            if own.is_empty() {
                listeners.remove(&self.admin);
            }
        }
    }
}

/// The rows of the last seconds, by the clock of the database: every web server writes and reads with the same one.
async fn recent() -> laravel::Result<Vec<Recent>> {
    db::query!(
        "SELECT id, admin_id FROM gp247_admin_notice
         WHERE id > (SELECT COALESCE(MAX(id), 0) FROM gp247_admin_notice
                     WHERE created_at < (clock_timestamp() AT TIME ZONE 'UTC') - make_interval(secs => {RECENT}))"
    )
    .select_as::<Recent>()
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hub taking `per_admin` streams each and `total` in all.
    fn hub(per_admin: usize, total: usize) -> NoticeHub {
        NoticeHub::new(HubLimits {
            per_admin,
            total,
            ..HubLimits::default()
        })
    }

    /// Whether `listening` heard something.
    async fn heard(listening: &Listening) -> bool {
        tokio::time::timeout(Duration::from_millis(5), listening.changed())
            .await
            .is_ok()
    }

    /// Row `id` for `admin`.
    fn row(id: i64, admin: &str) -> Recent {
        Recent {
            id,
            admin_id: Some(admin.to_string()),
        }
    }

    #[test]
    fn streams_are_limited_and_a_closed_one_makes_room() {
        let hub = hub(2, 3);
        let first = hub.listen("a");
        let second = hub.listen("a");
        assert!(first.is_some() && second.is_some());
        assert!(hub.listen("a").is_none(), "one administrator");
        let other = hub.listen("b");
        assert!(other.is_some());
        assert!(hub.listen("c").is_none(), "the whole server");
        assert_eq!(hub.open(), 3);
        drop(first);
        assert!(hub.listen("a").is_some());
        drop((second, other));
        assert_eq!(hub.open(), 0);
        assert!(lock(&hub.listeners).is_empty());
    }

    /// A waiting stream is woken, not only found out later.
    #[tokio::test]
    async fn a_waiting_stream_is_woken() {
        let hub = hub(1, 1);
        let listening = hub.listen("a").expect("a");
        let waiting = tokio::spawn(async move { listening.changed().await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        hub.tell("a");
        let woken = tokio::time::timeout(Duration::from_secs(2), waiting).await;
        assert!(woken.is_ok_and(|ended| ended.is_ok()));
        assert_eq!(hub.open(), 0);
    }

    #[tokio::test]
    async fn only_the_administrator_of_a_new_row_is_told_and_once() {
        let hub = hub(3, 9);
        let (first, second, other) = (hub.listen("a"), hub.listen("a"), hub.listen("b"));
        let (first, second, other) = (first.expect("a"), second.expect("a"), other.expect("b"));
        hub.tell_new(&[row(7, "a"), row(8, "a")]);
        assert!(heard(&first).await && heard(&second).await && !heard(&other).await);
        hub.tell_new(&[row(7, "a"), row(8, "a")]);
        assert!(!heard(&first).await, "told already");
        hub.tell_new(&[row(6, "b"), row(8, "a")]);
        assert!(heard(&other).await, "a row committed late");
        assert!(!heard(&first).await);
    }
}
