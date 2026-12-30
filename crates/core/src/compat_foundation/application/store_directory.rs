//! Process-wide resolver of request hosts to stores, over the active store domains of `gp247_admin_store`.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-003
// @aidlc-adr ADR-compat-foundation-store-resolution-by-host
// @aidlc-adr ADR-compat-foundation-versioned-runtime-cache
// @aidlc-adr ADR-compat-foundation-framework-first

use std::sync::Arc;

use laravel::db;

use super::cache_version::VersionedMemo;
use crate::compat_foundation::domain::store_host::{DuplicateDomain, HostMap, StoreDomain};
use crate::kernel::{DomainError, StoreId};

/// Cache group of the store domain list; bump it after a store's domain or status changes.
pub const STORES_GROUP: &str = "stores";

/// Row of an open store that declares a domain.
#[derive(Debug, db::FromRow)]
struct StoreDomainRow {
    id: String,
    domain: String,
}

/// Resolves request hosts against a [`HostMap`] memoized per process and refreshed through the shared
/// version of [`STORES_GROUP`], so host resolution does not query the database per request.
///
/// AI-DLC: unit compat-foundation · story US-CMP-003
pub struct StoreHosts {
    memo: VersionedMemo<Arc<HostMap>>,
}

impl StoreHosts {
    /// Empty resolver; another process's change is seen within `interval_ms` once announced.
    pub fn new(interval_ms: u64) -> Self {
        Self {
            memo: VersionedMemo::new(interval_ms),
        }
    }

    /// Store of a request host; `None` means the host belongs to no store and must be refused.
    ///
    /// Parameters: `host` — request host (already stripped of untrusted forwarding); `root_host` — host of
    /// `APP_URL`, always answered by the root store.
    /// Errors: when nothing was loaded yet and the version store or the database cannot be read.
    pub async fn resolve(&self, host: &str, root_host: Option<&str>) -> Result<Option<StoreId>, DomainError> {
        let map = self.memo.get(STORES_GROUP, load).await?;
        Ok(map.resolve(host, root_host))
    }
}

/// Loads the domain list and reports domains claimed by several stores.
async fn load() -> Result<Arc<HostMap>, DomainError> {
    let (map, duplicates) = HostMap::build(active_domains().await?);
    for duplicate in &duplicates {
        report_duplicate(duplicate);
    }
    Ok(Arc::new(map))
}

/// Open stores that declare a domain; rows with an invalid id are skipped (and logged).
///
/// Errors: [`DomainError`] when the stores cannot be read (the cause is logged).
async fn active_domains() -> Result<Vec<StoreDomain>, DomainError> {
    let rows: Vec<StoreDomainRow> = db::query!(
        "SELECT id, domain FROM gp247_admin_store WHERE status = 1 AND domain IS NOT NULL AND domain <> '' ORDER BY id"
    )
    .select_as()
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "cannot read store domains");
        DomainError::Conflict("store directory unavailable".into())
    })?;
    Ok(rows
        .into_iter()
        .filter_map(|row| match StoreId::parse(&row.id) {
            Ok(store_id) => Some(StoreDomain {
                store_id,
                domain: row.domain,
            }),
            Err(_) => {
                tracing::warn!(store_id = %row.id, "skipping store with an invalid id");
                None
            }
        })
        .collect())
}

/// Several open stores saved the same domain; requests for it are refused until an operator fixes it.
fn report_duplicate(duplicate: &DuplicateDomain) {
    let stores: Vec<&str> = duplicate.stores.iter().map(StoreId::as_str).collect();
    tracing::error!(host = %duplicate.host, ?stores, "several open stores saved the same domain; refusing requests for it");
}
