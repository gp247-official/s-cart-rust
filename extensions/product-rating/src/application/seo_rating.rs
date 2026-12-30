//! The rating search engines see on a product page (`aggregateRating` of its structured data): the approved reviews
//! only, and nothing while the plugin is off for the store.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-seo-aggregate-rating
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::application::active::ActiveExtensions;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_front::seo::application::registry::{ProductRatingResolver, Rating, SeoFuture};

use super::queries::summary;
use super::settings::settings;
use crate::CONFIG_KEY;

/// Answers the rating of a product for its structured data.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-seo-aggregate-rating
#[derive(Debug, Clone, Copy, Default)]
pub struct SeoRating;

impl ProductRatingResolver for SeoRating {
    fn rating<'a>(&'a self, product_id: &'a str, store: &'a StoreId) -> SeoFuture<'a, Option<Rating>> {
        Box::pin(async move {
            match rating(product_id, store).await {
                Ok(rating) => Ok(rating),
                Err(error) => {
                    // WHY not an error: a page without its rating is better than a page without structured data.
                    tracing::warn!(%error, product = product_id, "product rating unavailable for structured data");
                    Ok(None)
                }
            }
        })
    }
}

/// The rating of `product_id` in `store`, when the plugin runs there and the product has approved reviews.
async fn rating(product_id: &str, store: &StoreId) -> laravel::Result<Option<Rating>> {
    let active = laravel::resolve::<ActiveExtensions>().await?.current().await;
    if !active.is_enabled(ExtensionGroup::Plugins, CONFIG_KEY, store) {
        return Ok(None);
    }
    let scale = settings(store).await?.scale;
    let summary = summary(store, product_id, scale).await?;
    Ok((summary.count > 0).then(|| Rating {
        value: f64::from(summary.average_tenths) / 10.0,
        count: i64::from(summary.count),
        best: Some(f64::from(summary.max)),
    }))
}
