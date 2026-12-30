//! State of the product search index (`empty` → `building` → `ready`, plus "rebuilding" while a ready index is
//! rebuilt), kept with S-Cart PHP's keys in `gp247_admin_config` (group `shop_search`, global store `0`).
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-story US-SADM-product-search-settings
// @aidlc-adr ADR-storefront-product-search-index

use std::time::Duration;

use laravel::cache;
use laravel::db;
use serde::{Deserialize, Serialize};

/// Config group of the index keys.
const GROUP: &str = "shop_search";
/// Global store of the keys.
const GLOBAL_STORE: &str = "0";
/// Key of the state.
pub const KEY_STATE: &str = "product_search_index_state";
/// Key of the rebuild cursor (last product id indexed).
pub const KEY_CURSOR: &str = "product_search_index_cursor";
/// Key of the time the index was last completed.
pub const KEY_BUILT_AT: &str = "product_search_index_built_at";
/// Key of the "rebuilding a ready index" flag.
pub const KEY_REBUILDING: &str = "product_search_index_rebuilding";
/// Cache key of the state rows.
const CACHE_KEY: &str = "gp247:storefront:search_state";
/// How long searches reuse the state without reading it again.
const STATE_TTL: Duration = Duration::from_secs(5);

/// Life cycle of the index.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IndexState {
    /// Never built; searches use the plain `LIKE` fallback.
    Empty,
    /// First build running; searches still use the fallback.
    Building,
    /// Built; searches use the index.
    Ready,
}

impl IndexState {
    /// Stored text.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Building => "building",
            Self::Ready => "ready",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "empty" => Some(Self::Empty),
            "building" => Some(Self::Building),
            "ready" => Some(Self::Ready),
            _ => None,
        }
    }
}

/// The index state with its details.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexStatus {
    /// State.
    pub state: IndexState,
    /// A ready index is being rebuilt.
    pub rebuilding: bool,
    /// Last product id indexed by the running rebuild.
    pub cursor: Option<String>,
    /// When the last build finished.
    pub built_at: Option<String>,
}

impl IndexStatus {
    /// Whether a build was started and has not reached its end.
    pub fn unfinished(&self) -> bool {
        self.rebuilding || self.state == IndexState::Building
    }
}

#[derive(Debug, Clone, db::FromRow)]
struct KeyRow {
    key: String,
    value: String,
}

/// The current status (cached a few seconds). Without a stored state the index is `ready` when it has a document
/// for every product, as PHP infers it.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub async fn status() -> laravel::Result<IndexStatus> {
    cache::remember(CACHE_KEY, STATE_TTL, async || load().await).await
}

async fn load() -> laravel::Result<IndexStatus> {
    let rows = db::query!(
        "SELECT key, COALESCE(value, '') AS value FROM gp247_admin_config WHERE store_id = {GLOBAL_STORE}
         AND key IN ({KEY_STATE}, {KEY_CURSOR}, {KEY_BUILT_AT}, {KEY_REBUILDING})"
    )
    .select_as::<KeyRow>()
    .await?;
    let value = |key: &str| {
        rows.iter()
            .find(|row| row.key == key)
            .map(|row| row.value.clone())
            .filter(|v| !v.is_empty())
    };
    let state = match value(KEY_STATE).and_then(|text| IndexState::parse(&text)) {
        Some(state) => state,
        None => inferred().await?,
    };
    Ok(IndexStatus {
        state,
        rebuilding: value(KEY_REBUILDING).as_deref() == Some("1"),
        cursor: value(KEY_CURSOR),
        built_at: value(KEY_BUILT_AT),
    })
}

/// `ready` when every product has a document, else `empty`.
async fn inferred() -> laravel::Result<IndexState> {
    let counts = db::query!(
        "SELECT (SELECT COUNT(*) FROM gp247_shop_search_doc)::bigint AS docs, (SELECT COUNT(*) FROM gp247_shop_product)::bigint AS products"
    )
    .select_as::<(i64, i64)>()
    .await?;
    let (docs, products) = counts.into_iter().next().unwrap_or_default();
    Ok(if docs >= products {
        IndexState::Ready
    } else {
        IndexState::Empty
    })
}

/// Stores `value` under `key` and drops the cached status.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
pub async fn put(key: &'static str, value: Option<&str>) -> laravel::Result<()> {
    let value = value.unwrap_or_default().to_string();
    db::query!(
        "INSERT INTO gp247_admin_config (\"group\", code, key, value, store_id, sort, created_at, updated_at)
         VALUES ({GROUP}, {GROUP}, {key}, {value}, {GLOBAL_STORE}, 0, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
         ON CONFLICT (key, store_id) DO UPDATE SET value = EXCLUDED.value, updated_at = EXCLUDED.updated_at"
    )
    .insert()
    .await?;
    forget().await;
    Ok(())
}

/// Drops the cached status so the next search reads it again.
pub async fn forget() {
    if let Err(error) = cache::forget(CACHE_KEY).await {
        tracing::warn!(%error, "search index state cache not cleared; it expires in seconds");
    }
}
