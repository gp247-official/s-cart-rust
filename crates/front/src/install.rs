//! What the front adds to a new site, and the labels every update brings.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-adr ADR-installer-deploy-install-step-registry
// @aidlc-adr ADR-installer-deploy-fresh-install-defaults

use std::sync::Arc;

use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::installer_deploy::{InstallContext, InstallStep, RefreshFuture, StepFuture, StepKind, install_steps};
use gp247_core::kernel::StoreId;
use laravel::config::Config;
use laravel::db;

use crate::front_admin::infrastructure::seed::seed_front_admin;
use crate::install_sample::SampleContent;
use crate::storefront::application::cms::CONTENT_GROUP;

/// Link groups of S-Cart PHP, `(code, name)`.
const LINK_GROUPS: [(&str, &str); 7] = [
    ("menu", "Menu main"),
    ("menu_left", "Menu left"),
    ("menu_right", "Menu right"),
    ("footer", "Footer main"),
    ("footer_left", "Footer left"),
    ("footer_right", "Footer right"),
    ("sidebar", "Sidebar"),
];
/// Banner types of S-Cart PHP, `(code, name)`.
const BANNER_TYPES: [(&str, &str); 7] = [
    ("banner", "Banner main"),
    ("background", "Background website"),
    ("breadcrumb", "Breadcrumb"),
    ("banner-store", "Banner store"),
    ("banner-left", "Banner left"),
    ("banner-right", "Banner right"),
    ("other", "Other"),
];

/// Declares the front's install steps; runs in the provider's `config` hook.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub fn declare(config: &mut Config) {
    install_steps(config)
        .add(Arc::new(CmsGroups))
        .add(Arc::new(Labels))
        .add(Arc::new(SampleContent));
}

/// Link groups and banner types, without which the first link or banner cannot be filed, and the product's own menu link
/// when its name and address are declared.
struct CmsGroups;

impl InstallStep for CmsGroups {
    fn name(&self) -> &'static str {
        "front.cms_groups"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, context: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async move {
            let store = StoreId::ROOT;
            let mut added = 0;
            for (code, name) in LINK_GROUPS {
                added += db::query!(
                    "INSERT INTO gp247_front_link_group (code, name, store_id, created_at, updated_at)
                     VALUES ({code}, {name}, {store}, now(), now()) ON CONFLICT (store_id, code) DO NOTHING"
                )
                .update()
                .await?;
            }
            for (code, name) in BANNER_TYPES {
                added += db::query!(
                    "INSERT INTO gp247_front_banner_type (code, name, store_id, created_at, updated_at)
                     VALUES ({code}, {name}, {store}, now(), now()) ON CONFLICT (store_id, code) DO NOTHING"
                )
                .update()
                .await?;
            }
            if let Some((name, url)) = context.product.menu_link() {
                let id = laravel::str::uuid7().to_string();
                added += db::query!(
                    r#"INSERT INTO gp247_front_link (id, name, url, target, "group", status, sort, store_id, created_at, updated_at)
                       SELECT {id}, {name}, {url}, '_self', 'menu', 1, 1, {store}, now(), now()
                       WHERE NOT EXISTS (SELECT 1 FROM gp247_front_link WHERE store_id = {store} AND "group" = 'menu')"#
                )
                .update()
                .await?;
            }
            Ok(added)
        })
    }

    fn refresh(&self) -> RefreshFuture<'_> {
        Box::pin(async {
            CacheStoreVersion.bump(CONTENT_GROUP).await?;
            Ok(())
        })
    }
}

/// Labels of the front CMS screens.
struct Labels;

impl InstallStep for Labels {
    fn name(&self) -> &'static str {
        "front.labels"
    }

    fn kind(&self) -> StepKind {
        StepKind::Converge
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async { Ok(seed_front_admin().await?.translations) })
    }
}
