//! Settings of a store (S-Cart PHP keys `productrating_*`): a GLOBAL value each store may override.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-admin-config
// @aidlc-story US-product-rating-store-setup
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use std::collections::BTreeMap;

use gp247_core::kernel::StoreId;
use gp247_shop::compat_foundation::application::settings::effective;

use crate::domain::review::RatingScale;

/// Setting: a review needs a qualifying order.
pub const REQUIRE_PURCHASED: &str = "productrating_require_purchased";
/// Setting: new and edited reviews show without moderation.
pub const AUTO_APPROVE: &str = "productrating_auto_approve";
/// Setting: photos may be attached (kept for PHP parity; photos come after 1.0).
pub const ALLOW_IMAGE: &str = "productrating_allow_image";
/// Setting: most photos per review (kept for PHP parity).
pub const IMAGE_MAX: &str = "productrating_image_max";
/// Setting: highest rating, 5 or 10.
pub const RATING_MAX: &str = "productrating_rating_max";

/// The review settings in force for a store.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-admin-config
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewSettings {
    /// A review needs a qualifying order.
    pub require_purchased: bool,
    /// Reviews show without moderation.
    pub auto_approve: bool,
    /// Highest rating.
    pub scale: RatingScale,
}

impl ReviewSettings {
    /// Settings from stored `values`; a store that never saved any gets S-Cart PHP's defaults (purchase required,
    /// moderated, five stars), so a new store needs no seed.
    pub fn from_values(values: &BTreeMap<String, String>) -> Self {
        let switch = |key: &str, default: bool| {
            values
                .get(key)
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
                .map_or(default, |value| value != "0")
        };
        Self {
            require_purchased: switch(REQUIRE_PURCHASED, true),
            auto_approve: switch(AUTO_APPROVE, false),
            scale: RatingScale::from_setting(values.get(RATING_MAX).map(String::as_str)),
        }
    }
}

/// The settings of `store` (its own values over the shared ones).
///
/// # Errors
///
/// Configuration failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-admin-config
pub async fn settings(store: &StoreId) -> laravel::Result<ReviewSettings> {
    Ok(ReviewSettings::from_values(&effective(store).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn a_store_without_settings_gets_the_php_defaults() {
        let defaults = ReviewSettings::from_values(&BTreeMap::new());
        assert!(defaults.require_purchased && !defaults.auto_approve);
        assert_eq!(defaults.scale, RatingScale::FIVE);
    }

    #[test]
    fn saved_values_win() {
        let saved = ReviewSettings::from_values(&values(&[
            (REQUIRE_PURCHASED, "0"),
            (AUTO_APPROVE, "1"),
            (RATING_MAX, "10"),
        ]));
        assert!(!saved.require_purchased && saved.auto_approve);
        assert_eq!(saved.scale, RatingScale::TEN);
        assert!(ReviewSettings::from_values(&values(&[(REQUIRE_PURCHASED, " ")])).require_purchased);
    }
}
