//! Background work of the search index: re-index changed products, catch up stale documents after a brand or
//! category rename, rebuild the whole index in slices under one lock (ADR-storefront-product-search-index 4, 7).
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-story US-SADM-product-search-settings
// @aidlc-adr ADR-storefront-product-search-index

use std::time::{Duration, Instant};

use laravel::cache;
use laravel::event::{Event, listener};
use laravel::queue::{Queueable, job};

use crate::shop_admin::application::events::{CatalogChanged, ProductDeleted, ProductSaved};
use crate::storefront::application::search_index::{
    BATCH, index_products, mark_saved, mark_stale, products_after, refresh_statistics, remove, remove_orphans,
    waiting_products,
};
use crate::storefront::application::search_state::{
    IndexState, KEY_BUILT_AT, KEY_CURSOR, KEY_REBUILDING, KEY_STATE, put, status,
};

/// Products indexed per rebuild slice.
pub const REBUILD_SLICE: usize = 500;
/// Cache key of the rebuild lock.
pub const REBUILD_LOCK: &str = "gp247_product_search_rebuild_lock";
/// Lifetime of the rebuild lock; each slice renews it.
const LOCK_TTL: Duration = Duration::from_secs(60);
/// How long one job works through a long list before it hands the rest to a new job: well below the minute a job may
/// take, and short enough that an update of the site does not wait for it.
const JOB_BUDGET: Duration = Duration::from_secs(20);

/// Re-indexes products after they were saved.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
#[derive(Debug, Clone, Queueable)]
pub struct IndexProducts {
    /// Product ids.
    pub ids: Vec<String>,
}

// WHY several tries on every job here: a worker that is killed uses one up (the framework counts the broken run).
#[job(name = "shop.search.index", tries = 5, backoff = [10.seconds(), 1.minutes(), 10.minutes()])]
impl IndexProducts {
    async fn handle(self) -> laravel::Result<()> {
        index_products(&self.ids).await.map(|_| ())
    }
}

/// Removes deleted products from the index.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
#[derive(Debug, Clone, Queueable)]
pub struct RemoveProducts {
    /// Product ids.
    pub ids: Vec<String>,
}

#[job(name = "shop.search.remove", tries = 5, backoff = [10.seconds(), 1.minutes(), 10.minutes()])]
impl RemoveProducts {
    async fn handle(self) -> laravel::Result<()> {
        remove(&self.ids).await
    }
}

/// Re-indexes stale documents until none is left.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
#[derive(Debug, Clone, Queueable)]
pub struct IndexStale;

#[job(name = "shop.search.index_stale", tries = 5, backoff = [10.seconds(), 1.minutes(), 10.minutes()])]
impl IndexStale {
    async fn handle(self) -> laravel::Result<()> {
        if !catch_up(JOB_BUDGET).await? {
            IndexStale.dispatch().await?;
        }
        Ok(())
    }
}

/// Indexes the products that wait for it, for about `budget`. Returns whether none is left. An index that is not built
/// yet is left to its first build.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub async fn catch_up(budget: Duration) -> laravel::Result<bool> {
    if status().await?.state != IndexState::Ready {
        return Ok(true);
    }
    let started = Instant::now();
    loop {
        let stale = waiting_products(BATCH).await?;
        if stale.is_empty() {
            return Ok(true);
        }
        index_products(&stale).await?;
        if started.elapsed() >= budget {
            return Ok(false);
        }
    }
}

/// A part of a full rebuild; dispatches the next part until every product is indexed.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
#[derive(Debug, Clone, Queueable)]
pub struct RebuildSlice {
    /// Owner token of the rebuild lock.
    pub owner: String,
}

#[job(name = "shop.search.rebuild_slice", tries = 5, backoff = [10.seconds(), 1.minutes(), 10.minutes()])]
impl RebuildSlice {
    async fn handle(self) -> laravel::Result<()> {
        if let SliceOutcome::Continue(owner) = rebuild_part(&self.owner, JOB_BUDGET).await? {
            RebuildSlice { owner }.dispatch().await?;
        }
        Ok(())
    }
}

/// Indexes slices for about `budget`.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
pub async fn rebuild_part(owner: &str, budget: Duration) -> laravel::Result<SliceOutcome> {
    let started = Instant::now();
    loop {
        let outcome = rebuild_slice(owner).await?;
        if !matches!(outcome, SliceOutcome::Continue(_)) || started.elapsed() >= budget {
            return Ok(outcome);
        }
    }
}

/// Whether `owner` may go on with the rebuild. The lock of a worker that was killed has run out when the next one gets
/// its job: that one takes the lock again, unless the rebuild is finished or another one has started.
async fn holds_lock(owner: &str) -> laravel::Result<bool> {
    let held: Option<String> = cache::get(REBUILD_LOCK).await?;
    if held.is_some() {
        return Ok(held.as_deref() == Some(owner));
    }
    Ok(status().await?.unfinished() && cache::add(REBUILD_LOCK, owner.to_string(), LOCK_TTL).await?)
}

/// What one rebuild slice did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SliceOutcome {
    /// More products remain; the lock is renewed for `owner`.
    Continue(String),
    /// Every product is indexed; the index is ready.
    Done,
    /// Another rebuild holds the lock; this one stops.
    LockLost,
}

/// Indexes the next [`REBUILD_SLICE`] products after the stored cursor.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
pub async fn rebuild_slice(owner: &str) -> laravel::Result<SliceOutcome> {
    if !holds_lock(owner).await? {
        return Ok(SliceOutcome::LockLost);
    }
    let cursor = status().await?.cursor.unwrap_or_default();
    let ids = products_after(&cursor, REBUILD_SLICE).await?;
    if ids.is_empty() {
        remove_orphans().await?;
        // WHY: a first build fills the tables at once; fresh statistics keep the search plans on their indexes.
        refresh_statistics().await?;
        put(KEY_STATE, Some(IndexState::Ready.as_str())).await?;
        put(KEY_REBUILDING, Some("0")).await?;
        put(KEY_CURSOR, None).await?;
        put(KEY_BUILT_AT, Some(&laravel::now().datetime().to_string())).await?;
        cache::forget(REBUILD_LOCK).await?;
        return Ok(SliceOutcome::Done);
    }
    // WHY renewed before the slice: a slice slower than the lock lifetime must not let a second rebuild start.
    cache::put(REBUILD_LOCK, owner.to_string(), LOCK_TTL).await?;
    index_products(&ids).await?;
    put(KEY_CURSOR, ids.last().map(String::as_str)).await?;
    Ok(SliceOutcome::Continue(owner.to_string()))
}

/// Whether a worker is on a rebuild, or takes one up again within a minute.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
pub async fn rebuild_is_running() -> laravel::Result<bool> {
    let held: Option<String> = cache::get(REBUILD_LOCK).await?;
    Ok(held.is_some() && status().await?.unfinished())
}

/// Starts a full rebuild unless one is running, and queues its first slice. Returns whether a rebuild started.
///
/// # Errors
///
/// Database, cache or queue failures.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
pub async fn start_rebuild(owner: &str) -> laravel::Result<bool> {
    let begun = begin_rebuild(owner).await?;
    if begun {
        RebuildSlice {
            owner: owner.to_string(),
        }
        .dispatch()
        .await?;
    }
    Ok(begun)
}

/// Prepares a full rebuild unless one is running: takes the lock and marks the state (`building`, or `ready` +
/// rebuilding). The caller goes on with [`rebuild_slice`] or [`rebuild_part`]. Returns whether it may.
///
/// WHY always from the first product: where a rebuild was given up says nothing about the products before it. They may
/// have been indexed long ago, or by an earlier version. (A job that is handed out again does go on where it stopped.)
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
pub async fn begin_rebuild(owner: &str) -> laravel::Result<bool> {
    if !cache::add(REBUILD_LOCK, owner.to_string(), LOCK_TTL).await? {
        return Ok(false);
    }
    put(KEY_CURSOR, None).await?;
    if status().await?.state == IndexState::Ready {
        put(KEY_REBUILDING, Some("1")).await?;
    } else {
        put(KEY_STATE, Some(IndexState::Building.as_str())).await?;
    }
    Ok(true)
}

/// Hands the products that wait to be indexed to a worker. Run every hour, for the ones whose job was given up.
///
/// # Errors
///
/// Database, cache or queue failures.
///
/// AI-DLC: unit storefront · story US-CMP-product-search-index-schema
pub async fn catch_up_later() -> laravel::Result<()> {
    if status().await?.state == IndexState::Ready && !waiting_products(1).await?.is_empty() {
        IndexStale.dispatch().await?;
    }
    Ok(())
}

/// Reports why the index is behind. WHY not returned: the product is saved already, and the first listener that fails keeps the
/// others from hearing of it.
fn behind(result: laravel::Result<()>) {
    if let Err(error) = result {
        laravel::report(error.context("the search index is behind"));
    }
}

/// Re-indexes a saved product.
#[listener]
pub async fn index_saved_product(event: Event<ProductSaved>) {
    behind(index_later(&event).await);
}

/// Has the product of `event` indexed by a job.
async fn index_later(event: &ProductSaved) -> laravel::Result<()> {
    // WHY first: should its job be given up, the product is still known to be out of date.
    mark_saved(std::slice::from_ref(&event.id)).await?;
    IndexProducts {
        ids: vec![event.id.clone()],
    }
    .dispatch()
    .await
    .map(|_| ())
}

/// Removes a deleted product from the index.
#[listener]
pub async fn remove_deleted_product(event: Event<ProductDeleted>) {
    let job = RemoveProducts {
        ids: vec![event.id.clone()],
    };
    behind(job.dispatch().await.map(|_| ()));
}

/// Marks the products of a renamed brand or category stale and catches them up.
#[listener]
pub async fn reindex_after_catalog_change(event: Event<CatalogChanged>) -> laravel::Result<()> {
    if mark_stale(event.kind, &event.ids).await? > 0 {
        IndexStale.dispatch().await?;
    }
    Ok(())
}
