//! Sandbox processes between two jobs. A process only ever works for one owner (a template with the plugins on its
//! pages), because what an owner's views leave in memory counts against the next job; and it ends when nothing asked
//! for it for a while.
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// One thing waiting for its owner's next job.
#[derive(Debug)]
struct Idle<T> {
    owner: String,
    since: Instant,
    item: T,
}

/// Items and whether something watches over their age.
#[derive(Debug)]
struct Shelf<T> {
    items: Vec<Idle<T>>,
    watched: bool,
}

/// What is idle, by owner; dropping an item ends it.
#[derive(Debug)]
pub struct IdleList<T> {
    shelf: Arc<Mutex<Shelf<T>>>,
    longest: Duration,
}

/// The shelf behind `shelf`, also after a panic: it holds no half-made state.
fn open<T>(shelf: &Mutex<Shelf<T>>) -> MutexGuard<'_, Shelf<T>> {
    shelf.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<T: Send + 'static> IdleList<T> {
    /// A list that keeps an item for `longest` at most.
    pub fn new(longest: Duration) -> Self {
        Self {
            shelf: Arc::new(Mutex::new(Shelf {
                items: Vec::new(),
                watched: false,
            })),
            longest,
        }
    }

    /// The item `owner` used last for which `usable` holds; its other items that are not usable are dropped.
    pub fn take(&self, owner: &str, mut usable: impl FnMut(&mut T) -> bool) -> Option<T> {
        let mut shelf = open(&self.shelf);
        while let Some(at) = shelf.items.iter().rposition(|idle| idle.owner == owner) {
            let mut idle = shelf.items.remove(at);
            if usable(&mut idle.item) {
                return Some(idle.item);
            }
        }
        None
    }

    /// Drops the items that waited longest until at most `count` are left.
    pub fn shrink_to(&self, count: usize) {
        let mut shelf = open(&self.shelf);
        let extra = shelf.items.len().saturating_sub(count);
        shelf.items.drain(..extra);
    }

    /// Keeps `item` for the next job of `owner`. Needs a running async runtime, where old items are dropped.
    pub fn put(&self, owner: &str, item: T) {
        let mut shelf = open(&self.shelf);
        shelf.items.push(Idle {
            owner: owner.to_string(),
            since: Instant::now(),
            item,
        });
        if !shelf.watched {
            shelf.watched = true;
            let (shelf, longest) = (Arc::downgrade(&self.shelf), self.longest);
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(longest / 2).await;
                    // WHY weak: the watch must not keep the list of a stopped application alive.
                    let Some(shelf) = shelf.upgrade() else { return };
                    let mut shelf = open(&shelf);
                    shelf.items.retain(|idle| idle.since.elapsed() < longest);
                    if shelf.items.is_empty() {
                        shelf.watched = false;
                        return;
                    }
                }
            });
        }
    }

    /// Number of idle items.
    #[cfg(test)]
    fn len(&self) -> usize {
        open(&self.shelf).items.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_owner_only_gets_back_what_it_used() {
        let list = IdleList::new(Duration::from_secs(60));
        list.put("Mini@1.0", 1);
        list.put("Other@1.0", 2);
        list.put("Mini@1.0", 3);
        assert_eq!(list.take("Third@1.0", |_| true), None);
        assert_eq!(
            list.take("Mini@1.0", |item| *item != 3),
            Some(1),
            "the unusable one is dropped"
        );
        assert_eq!(list.take("Mini@1.0", |_| true), None);
        assert_eq!(list.take("Other@1.0", |_| true), Some(2));
    }

    #[tokio::test]
    async fn the_longest_waiting_items_make_room() {
        let list = IdleList::new(Duration::from_secs(60));
        for (owner, item) in [("a", 1), ("b", 2), ("c", 3)] {
            list.put(owner, item);
        }
        list.shrink_to(5);
        assert_eq!(list.len(), 3);
        list.shrink_to(1);
        assert_eq!((list.len(), list.take("c", |_| true)), (1, Some(3)));
    }

    #[tokio::test]
    async fn items_nobody_asks_for_are_dropped_after_a_while() {
        let list = IdleList::new(Duration::from_millis(40));
        for round in 0..2 {
            list.put("a", round);
            assert_eq!(list.len(), 1);
            let started = Instant::now();
            while list.len() > 0 {
                assert!(
                    started.elapsed() < Duration::from_secs(20),
                    "round {round}: still there"
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
    }
}
