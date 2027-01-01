//! Wires the shop catalog admin into the application: the plugin hooks of the catalog (empty unless a provider
//! adds some), the catalog screens and their registry entries.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-007
// @aidlc-adr ADR-shop-admin-catalog-screen-composition
// @aidlc-adr ADR-shop-admin-catalog-extension-hooks

use laravel::config::Config;
use laravel::container::Registrar;

use gp247_core::admin_shell::application::cache_actions::{CacheAction, cache_action};
use gp247_core::admin_shell::application::notices::notice_kind;
use gp247_core::admin_shell::application::store_info_fields::register_store_info_field;
use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;

use super::listeners::new_order::order_kind;
use super::store_currency_field::StoreCurrency;
use super::{dashboard, routes, settings_routes};
use crate::payment::{PaymentPurpose, register_purpose};
use crate::shop_admin::application::events::CATALOG_CACHE_GROUP;
use crate::shop_admin::application::hooks::{CatalogHooks, catalog_hooks};
use crate::shop_admin::application::order::hooks::{OrderHooks, order_hooks};
use crate::shop_admin::application::order::purposes::{OrderBalancePurpose, OrderCheckoutPurpose, OrderRefundPurpose};
use crate::shop_admin::application::sync_events;
use crate::storefront::application::display_currency::CURRENCY_GROUP;
use gp247_core::plugin_manager::application::capabilities::ProviderOwner;
use std::sync::Arc;

/// Declares the catalog hooks (so plugins registered after this crate can add theirs) and, when the admin area is
/// on, the catalog paths and menu.
///
/// AI-DLC: unit shop-admin · story US-SADM-007
pub fn config(config: &mut Config) {
    catalog_hooks(config);
    order_hooks(config);
    sync_events::declare(config);
    register_order_purposes(config);
    register_store_info_field(config, Arc::new(StoreCurrency));
    cache_action(
        config,
        CacheAction {
            key: "catalog",
            label: "admin.cache.action_catalog",
            hint: "admin.cache.action_catalog_hint",
            order: 15,
            run: || {
                Box::pin(async {
                    CacheStoreVersion.bump(CATALOG_CACHE_GROUP).await?;
                    CacheStoreVersion.bump(CURRENCY_GROUP).await?;
                    Ok(())
                })
            },
        },
    );
    if config.section::<CoreConfig>().routes_enabled {
        routes::declare(config);
        routes::declare_orders(config);
        settings_routes::declare(config);
        dashboard::declare(config);
        notice_kind(config, order_kind());
    }
    settings_routes::declare_shared(config);
}

/// Registers the payment purposes of orders (`order.balance`, `order.checkout`, `order.refund`) for payment requests.
fn register_order_purposes(config: &mut Config) {
    let purposes: [Arc<dyn PaymentPurpose>; 3] = [
        Arc::new(OrderBalancePurpose),
        Arc::new(OrderCheckoutPurpose),
        Arc::new(OrderRefundPurpose),
    ];
    for purpose in purposes {
        if let Err(error) = register_purpose(config, ProviderOwner::Core, purpose) {
            tracing::error!(%error, "an order payment purpose could not be registered");
        }
    }
}

/// Registers the catalog hooks every provider added in its `config` step, then mounts the catalog screens.
///
/// AI-DLC: unit shop-admin · story US-SADM-007
pub fn register(app: &mut Registrar) {
    let hooks = app.config().get::<CatalogHooks>().cloned().unwrap_or_default();
    app.instance(hooks);
    let order = app.config().get::<OrderHooks>().cloned().unwrap_or_default();
    app.instance(order);
    let enabled = app.config().section::<CoreConfig>().routes_enabled;
    routes::mount(app, enabled);
    settings_routes::mount(app, enabled);
    dashboard::mount(app, enabled);
}
