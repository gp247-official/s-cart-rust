//! Update notices from `check-update`, kept in the cache: the screens read what is kept, a button and an hourly
//! task ask again. A silent marketplace leaves everything working.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-license-and-updates

use laravel::cache;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use super::client::{MarketplaceClient, MarketplaceError};
use super::connection::connected;
use super::licenses::{store_verdicts, with_licenses};
use crate::plugin_manager::application::active::ActiveSnapshot;
use crate::plugin_manager::domain::tier::Tier;
use crate::plugin_manager::domain::update_notice::{LocalItem, UpdateNotice, still_due};
use crate::plugin_manager::domain::version::running_core;

/// Cache key of the last update check.
const UPDATE_CACHE_KEY: &str = "gp247:ext:update-check";
/// Minutes a failed check is kept: long enough not to insist, short enough to notice the marketplace is back.
const FAILED_CHECK_MINUTES: i64 = 30;

/// Result of the update check shown on the screens.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCheck {
    /// Newer releases.
    pub notices: Vec<UpdateNotice>,
    /// `check_failed` when the marketplace could not be asked, `marketplace_not_connected` / `marketplace_off` when
    /// this site does not ask it.
    pub error: Option<String>,
    /// When the marketplace was asked (Unix seconds), `None` when never.
    pub checked_at: Option<i64>,
}

impl UpdateCheck {
    /// A check that failed with `error`: what was known before (`notices`) still stands.
    fn failed(error: MarketplaceError, notices: Vec<UpdateNotice>, checked_at: Option<i64>) -> Self {
        let code = match error {
            MarketplaceError::Off | MarketplaceError::NotConnected | MarketplaceError::Refused => error.code().as_str(),
            MarketplaceError::Unreachable | MarketplaceError::BadResponse => "check_failed",
        };
        Self {
            notices,
            error: Some(code.to_string()),
            checked_at,
        }
    }

    /// The notices still due with what runs now; `accepted` names the extensions (`<Type>.<Key>`) whose stored
    /// license the marketplace accepted.
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-005
    pub fn due(&self, local: &[LocalItem], accepted: &[String]) -> Vec<UpdateNotice> {
        still_due(&self.notices, local, accepted)
    }
}

/// Drops the kept check, when what it was asked with no longer holds.
pub(super) async fn forget_update_check() {
    if let Err(error) = cache::forget(UPDATE_CACHE_KEY).await {
        tracing::warn!(%error, "the kept update check could not be dropped");
    }
}

/// The last update check kept in the cache, without asking the marketplace (the screens).
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub async fn cached_update_check() -> UpdateCheck {
    cache::get::<UpdateCheck>(UPDATE_CACHE_KEY)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// The last update check, asking the marketplace again when `force` or when nothing is cached. The screens call
/// it with `force = false` and never wait on the marketplace when a result is cached.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub async fn update_check(items: Vec<LocalItem>, force: bool) -> UpdateCheck {
    if !force && let Ok(Some(cached)) = cache::get::<UpdateCheck>(UPDATE_CACHE_KEY).await {
        return cached;
    }
    let (config, connection) = match connected().await {
        Ok(Ok(found)) => found,
        // WHY not kept: connecting the site must show its updates at once.
        Ok(Err(error)) => return UpdateCheck::failed(error, Vec::new(), None),
        Err(error) => {
            tracing::warn!(%error, "the marketplace connection could not be read");
            return UpdateCheck::default();
        }
    };
    let Ok(client) = laravel::resolve::<MarketplaceClient>().await else {
        return UpdateCheck::default();
    };
    let checked_at = Some(laravel::now().timestamp().as_second());
    let items = with_licenses(items).await;
    let result = match client
        .check(&config, &connection, &items, running_core().as_str())
        .await
    {
        Ok((notices, verdicts)) => {
            store_verdicts(&verdicts).await;
            UpdateCheck {
                notices,
                error: None,
                checked_at,
            }
        }
        Err(error) => UpdateCheck::failed(error, cached_update_check().await.notices, checked_at),
    };
    let ttl = if result.error.is_none() {
        i64::from(config.update_check_ttl_hours.max(1)).hours()
    } else {
        FAILED_CHECK_MINUTES.minutes()
    };
    if let Err(error) = cache::put(UPDATE_CACHE_KEY, result.clone(), ttl).await {
        tracing::warn!(%error, "could not keep the update check");
    }
    result
}

/// What runs here, as sent to `check-update`: templates, declarative and bundled plugins (services update
/// themselves).
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub fn local_items(snapshot: &ActiveSnapshot) -> Vec<LocalItem> {
    snapshot
        .all()
        .iter()
        .filter(|e| e.tier != Tier::Service)
        .map(|e| LocalItem {
            group: e.group.as_str().to_string(),
            key: e.key.clone(),
            version: e.version.as_str().to_string(),
            bundled: e.tier == Tier::Bundled,
            license: None,
        })
        .collect()
}
