//! Feature-Test: the buttons of the "Performance & cache" screen this crate adds — the sitemaps of every store are
//! written again, and pages changed by hand are read again.
// @aidlc-unit seo
// @aidlc-story US-AUI-performance-cache-screen
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

mod support;

use gp247_core::admin_shell::application::cache_actions::CacheActions;
use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::kernel::StoreId;
use gp247_front::seo::application::redirects;
use gp247_front::seo::application::sitemap::group;
use gp247_front::storefront::application::cms::CONTENT_GROUP;
use laravel::db;
use laravel::testing::prelude::*;
use support::seo::root_store;

const OTHER: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

/// Presses the button `key`.
async fn press(key: &str) {
    let actions = laravel::resolve::<CacheActions>().await.expect("actions");
    let action = actions.get(key).unwrap_or_else(|| panic!("no button {key}"));
    (action.run)().await.expect("run the action");
}

/// The version of cache group `group`.
async fn version(group: &str) -> u64 {
    CacheStoreVersion.current(group).await.expect("version")
}

/// The sitemap button reaches every store, not only the root one.
#[laravel::test(app = support::create)]
async fn the_sitemap_button_reaches_every_store(_app: Application) {
    root_store().await;
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status)
         VALUES ({OTHER}, 'other', 'other.example.test', 'en', 'USD', 1)"
    )
    .insert()
    .await
    .unwrap();
    let groups = [group(&StoreId::root()), group(&StoreId::parse(OTHER).unwrap())];
    let before = [version(&groups[0]).await, version(&groups[1]).await];
    press("sitemap").await;
    for (group, before) in groups.iter().zip(before) {
        assert_ne!(version(group).await, before, "{group}");
    }
}

/// The page button has pages, menus and redirects read again.
#[laravel::test(app = support::create)]
async fn the_page_button_has_pages_and_redirects_read_again(_app: Application) {
    root_store().await;
    let groups = [CONTENT_GROUP.to_string(), redirects::group(&StoreId::root())];
    let before = [version(&groups[0]).await, version(&groups[1]).await];
    press("content").await;
    for (group, before) in groups.iter().zip(before) {
        assert_ne!(version(group).await, before, "{group}");
    }
}
