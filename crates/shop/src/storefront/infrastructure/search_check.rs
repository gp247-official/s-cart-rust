//! Health check `product_search_index` (S-Cart PHP `ProductSearchHealthCheck`): while the index is missing or behind,
//! searches fall back to a slow scan or miss products.
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-adr ADR-storefront-product-search-index

use std::time::Duration;

use gp247_core::system_cli::domain::health::AlertFix;
use gp247_core::system_cli::{CheckFuture, HealthCheck, HealthLevel, HealthReport};
use laravel::db;

use crate::storefront::application::search_index::GROUP_KIND;
use crate::storefront::application::search_state::{IndexState, status};

/// The check of the search index.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub struct ProductSearchCheck;

/// Judges the index from its state and the number of products it does not hold.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn report(state: IndexState, missing: u64) -> HealthReport {
    match state {
        IndexState::Empty => HealthReport::new(
            HealthLevel::Warning,
            "the product search index was never built; build it on the product search screen",
        ),
        IndexState::Building => HealthReport::new(
            HealthLevel::Warning,
            "the product search index is still being built; if this does not end, look at the queue worker",
        )
        .with_notice("admin.alerts.product_search_index_building", &[]),
        IndexState::Ready if missing > 0 => HealthReport::new(
            HealthLevel::Warning,
            format!("{missing} product(s) are missing from the search index; build it again"),
        )
        .with_notice(
            "admin.alerts.product_search_index_behind",
            &[("count", missing.to_string())],
        ),
        IndexState::Ready => HealthReport::new(HealthLevel::Ok, "the product search index is complete"),
    }
}

impl HealthCheck for ProductSearchCheck {
    fn name(&self) -> &'static str {
        "product_search_index"
    }

    fn cache_for(&self) -> Duration {
        Duration::from_secs(300)
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "shop_search",
            label: "admin.alerts.fix_product_search",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let missing = db::query!(
                "SELECT COUNT(*) FROM gp247_shop_product p
                 WHERE COALESCE(p.kind, 0) <> {GROUP_KIND}
                   AND NOT EXISTS (SELECT 1 FROM gp247_shop_search_doc d WHERE d.product_id = p.id)"
            )
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
            Ok(report(status().await?.state, missing.unsigned_abs()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_index_passes() {
        let level = |state, missing| report(state, missing).level;
        assert_eq!(level(IndexState::Ready, 0), HealthLevel::Ok);
        assert_eq!(level(IndexState::Ready, 1), HealthLevel::Warning);
        assert_eq!(level(IndexState::Building, 0), HealthLevel::Warning);
        assert_eq!(level(IndexState::Empty, 0), HealthLevel::Warning);
    }
}
