//! Wires the front CMS admin into the application (ADR-front-admin-admin-plugin-registration): registry
//! declarations in the provider's `config` step, the admin screens in `register`.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-006
// @aidlc-adr ADR-front-admin-admin-plugin-registration

use std::sync::Arc;

use gp247_core::admin_shell::application::cache_actions::{CacheAction, cache_action};
use gp247_core::admin_shell::application::store_info_fields::register_store_info_field;
use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::kernel::StoreId;
use laravel::config::Config;
use laravel::container::{Container, Registrar};
use laravel::db;

use super::routes;
use super::store_template_field::StoreTemplate;
use crate::front_admin::application::layout_pages::{LayoutPages, layout_pages};
use crate::front_admin::domain::layout::FRONT_PAGES;
use crate::frontend_template_dev::application::render::TEMPLATES_GROUP;
use crate::seo::application::content_meta::SEO_META_GROUP;
use crate::seo::application::redirects;
use crate::storefront::application::cms::CONTENT_GROUP;

/// Owner name of the page types this crate declares.
const OWNER: &str = "gp247-front";

/// Declares the page types of the front screens and, when the admin area is on, the CMS paths and menu.
///
/// AI-DLC: unit front-admin · story US-FADM-006
pub fn config(config: &mut Config) {
    let pages = layout_pages(config);
    for (token, label) in FRONT_PAGES {
        pages.add(token, label, OWNER);
    }
    register_store_info_field(config, Arc::new(StoreTemplate));
    cache_action(
        config,
        CacheAction {
            key: "content",
            label: "admin.cache.action_content",
            hint: "admin.cache.action_content_hint",
            order: 10,
            run: || {
                Box::pin(async {
                    CacheStoreVersion.bump(CONTENT_GROUP).await?;
                    CacheStoreVersion.bump(SEO_META_GROUP).await?;
                    CacheStoreVersion.bump(TEMPLATES_GROUP).await?;
                    let stores: Vec<String> = db::table("gp247_admin_store").pluck::<String>("id").await?;
                    for store in stores.iter().filter_map(|id| StoreId::parse(id).ok()) {
                        CacheStoreVersion.bump(&redirects::group(&store)).await?;
                    }
                    Ok(())
                })
            },
        },
    );
    if config.section::<CoreConfig>().routes_enabled {
        routes::declare(config);
    }
}

/// Binds the page types every provider declared, then mounts the CMS screens when the admin area is on.
///
/// AI-DLC: unit front-admin · story US-FADM-004
pub fn register(app: &mut Registrar) {
    let pages = app.config().get::<LayoutPages>().cloned().unwrap_or_default();
    app.instance(pages);
    let enabled = app.config().section::<CoreConfig>().routes_enabled;
    routes::mount(app, enabled);
}

/// Refuses to start when a crate declared a malformed or conflicting page type.
///
/// # Errors
///
/// Every refused declaration.
///
/// AI-DLC: unit front-admin · story US-FADM-004
pub async fn boot(app: &Container) -> laravel::Result<()> {
    let pages = app.resolve::<LayoutPages>().await?;
    if pages.refused().is_empty() {
        Ok(())
    } else {
        Err(laravel::Error::msg(format!(
            "invalid layout page types: {}",
            pages.refused().join("; ")
        )))
    }
}
