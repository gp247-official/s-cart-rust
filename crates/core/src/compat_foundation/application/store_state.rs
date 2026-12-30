//! Which stores their owner closed for maintenance (`gp247_admin_store.active = 0`), kept in the process and refreshed
//! through the shared version of the store group, so a storefront request asks without a query. `active` belongs to the
//! store's owner; `status` (a store locked by the platform) is another matter and is not read here.
// @aidlc-unit compat-foundation
// @aidlc-story US-DEP-005
// @aidlc-adr ADR-storefront-maintenance-mode
// @aidlc-adr ADR-compat-foundation-versioned-runtime-cache

use std::collections::HashSet;
use std::sync::Arc;

use laravel::db;

use super::cache_version::VersionedMemo;
use super::store_directory::STORES_GROUP;
use crate::kernel::{DomainError, StoreId};

/// Stores in maintenance, memoized per process.
///
/// AI-DLC: unit compat-foundation · story US-DEP-005
pub struct StoreStates {
    memo: VersionedMemo<Arc<HashSet<String>>>,
}

impl StoreStates {
    /// Empty memory; another process's change is seen within `interval_ms` once announced.
    pub fn new(interval_ms: u64) -> Self {
        Self {
            memo: VersionedMemo::new(interval_ms),
        }
    }

    /// Whether `store` is closed for maintenance. When the answer was never read and cannot be read now, the store
    /// counts as open (and the failure is logged): a database that does not answer must not look like a decision of
    /// the owner.
    ///
    /// AI-DLC: unit compat-foundation · story US-DEP-005
    pub async fn in_maintenance(&self, store: &StoreId) -> bool {
        match self.memo.get(STORES_GROUP, closed_stores).await {
            Ok(closed) => closed.contains(store.as_str()),
            Err(error) => {
                tracing::error!(%error, "cannot read which stores are in maintenance; treating the store as open");
                false
            }
        }
    }

    /// Forgets the answers, for the process that just changed a store: its next question reads the stores again.
    pub fn reset(&self) {
        self.memo.reset();
    }
}

/// Ids of the stores in maintenance.
async fn closed_stores() -> Result<Arc<HashSet<String>>, DomainError> {
    let ids = db::table("gp247_admin_store")
        .filter(db::col("active").eq(0))
        .pluck::<String>("id")
        .await
        .map_err(|error| {
            tracing::error!(%error, "cannot read store states");
            DomainError::Conflict("store states unavailable".into())
        })?;
    Ok(Arc::new(ids.into_iter().collect()))
}
