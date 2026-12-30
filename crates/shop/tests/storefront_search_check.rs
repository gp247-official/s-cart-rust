//! Feature-Test: the owner is told when the product search index is missing, being built or behind the catalog.
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-adr ADR-storefront-product-search-index

mod support;

use gp247_core::admin_shell::application::cache_actions::CacheActions;
use gp247_core::admin_shell::application::system_alerts::recheck;
use gp247_core::admin_shell::domain::system_alert::{AlertLevel, Finding};
use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::events::CATALOG_CACHE_GROUP;
use gp247_shop::storefront::application::search_state::{KEY_STATE, put};
use laravel::testing::prelude::*;
use support::admin::create;
use support::storefront::{ROOT, index_ready, product};

/// What the check finds now.
async fn found() -> Finding {
    recheck()
        .await
        .expect("run the checks")
        .into_iter()
        .find(|finding| finding.name == "product_search_index")
        .expect("the check of the search index")
}

/// A complete index passes; a product added since, a build and a missing index are each told apart.
#[laravel::test(app = create)]
async fn the_state_of_the_search_index_is_told(_app: Application) {
    assert_test_database().await;
    product(ROOT, "lamp", "Lamp", "20").await;
    index_ready().await;
    assert_eq!(found().await.level, AlertLevel::Ok);

    product(ROOT, "chair", "Chair", "30").await;
    let behind = found().await;
    let notice = behind.notice.expect("its own text");
    assert_eq!(
        (behind.level, notice.key.as_str()),
        (AlertLevel::Warning, "admin.alerts.product_search_index_behind")
    );
    assert_eq!(notice.params, [("count".to_string(), "1".to_string())]);

    put(KEY_STATE, Some("building")).await.unwrap();
    assert!(found().await.notice.expect("its own text").key.ends_with("_building"));
    put(KEY_STATE, Some("empty")).await.unwrap();
    let empty = found().await;
    assert_eq!((empty.level, empty.notice), (AlertLevel::Warning, None));
}

/// The catalog button of the "Performance & cache" screen has categories and products read again.
#[laravel::test(app = create)]
async fn the_catalog_button_has_the_catalog_read_again(_app: Application) {
    assert_test_database().await;
    let before = CacheStoreVersion.current(CATALOG_CACHE_GROUP).await.unwrap();
    let actions = laravel::resolve::<CacheActions>().await.unwrap();
    (actions.get("catalog").expect("the button").run)().await.unwrap();
    assert_ne!(CacheStoreVersion.current(CATALOG_CACHE_GROUP).await.unwrap(), before);
}
