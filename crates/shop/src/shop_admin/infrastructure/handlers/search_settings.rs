//! `<admin>/shop_search`: the product search index screen of the root administrator — state, last build, a rebuild
//! button that runs the rebuild in the background (ADR-shop-admin-product-list-search-and-deferred-count 3).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-search-settings
// @aidlc-adr ADR-shop-admin-product-list-search-and-deferred-count
// @aidlc-adr ADR-storefront-product-search-index

use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::storefront::application::search_index::progress;
use crate::storefront::application::search_state::status;
use crate::storefront::infrastructure::jobs::{rebuild_is_running, start_rebuild};

/// Labels of the screen.
const LABELS: [&str; 14] = [
    "admin.search_index.title",
    "admin.search_index.state",
    "admin.search_index.state_empty",
    "admin.search_index.state_building",
    "admin.search_index.state_ready",
    "admin.search_index.rebuilding",
    "admin.search_index.built_at",
    "admin.search_index.progress",
    "admin.search_index.indexed",
    "admin.search_index.waiting",
    "admin.search_index.waiting_hint",
    "admin.search_index.rebuild",
    "admin.search_index.empty_warning",
    "admin.menu_titles.search_index",
];

/// Shows the state of the index.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-search-settings
pub async fn index() -> laravel::Result<Page> {
    let labels = translator().await?;
    let current = status().await?;
    let rebuilding = rebuild_is_running().await?;
    let progress = progress(current.cursor.as_deref()).await?;
    let texts: serde_json::Map<String, serde_json::Value> = LABELS
        .iter()
        .map(|key| ((*key).to_string(), json!(labels.get(key, &[]))))
        .collect();
    Ok(inertia::render(
        "shop::search/Settings",
        props! {
            "state" => current.state.as_str(),
            // WHY not the state alone: a rebuild that was given up would keep the button locked for ever.
            "rebuilding" => rebuilding,
            "percent" => rebuilding.then(|| progress.percent()),
            "builtAt" => current.built_at.unwrap_or_default(),
            "indexed" => progress.indexed,
            "products" => progress.products,
            "waiting" => progress.waiting(),
            "rebuildUrl" => route!(rebuild)?,
            "labels" => texts,
        },
    ))
}

/// Starts a rebuild unless one is running, and goes back to the screen.
///
/// # Errors
///
/// Database, cache, queue or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-search-settings
pub async fn rebuild() -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let owner = laravel::str::ulid().to_string();
    let message = if start_rebuild(&owner).await? {
        "admin.search_index.rebuild_started"
    } else {
        "admin.search_index.rebuild_running"
    };
    inertia::flash(STATUS_FLASH, labels.get(message, &[]))?;
    Ok(Redirect::to(&route!(index)?))
}
