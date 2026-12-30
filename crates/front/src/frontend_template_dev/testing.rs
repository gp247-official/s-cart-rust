//! Test helpers for crates whose handlers render storefront screens (feature `testing`).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-shared-data-map
// @aidlc-adr ADR-frontend-template-dev-materialized-data-map

use serde::Serialize;

use super::domain::data_map::DataMap;
use super::domain::screen::ScreenId;

/// Asserts that `context` provides every variable the shared data map requires for `screen`, given the
/// `conditions` that hold (for example `logged_in`, `shop`, `captcha`), so a handler cannot drift from what
/// templates are promised.
///
/// # Panics
///
/// When `context` does not serialize to an object, or misses required keys (all of them are listed).
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-shared-data-map
#[track_caller]
pub fn assert_screen_context(screen: ScreenId, context: &impl Serialize, conditions: &[&str]) {
    let value =
        serde_json::to_value(context).unwrap_or_else(|error| panic!("context of {screen} does not serialize: {error}"));
    assert!(value.is_object(), "context of {screen} must serialize to an object");
    let missing = DataMap::embedded().missing_keys(screen, &value, conditions);
    assert!(
        missing.is_empty(),
        "context of {screen} misses data map keys: {}",
        missing.join(", ")
    );
}

/// The sample context of `screen` from the shared data map (common values plus the screen's own).
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-shared-data-map
pub fn sample_context(screen: ScreenId) -> serde_json::Value {
    DataMap::embedded().fixture(screen)
}
