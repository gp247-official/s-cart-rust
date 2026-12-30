//! What the shop adds to a new site, and the settings, permissions and labels every update brings.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-adr ADR-installer-deploy-install-step-registry
// @aidlc-adr ADR-installer-deploy-sample-content

use std::sync::Arc;

use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::installer_deploy::{InstallContext, InstallStep, RefreshFuture, StepFuture, StepKind, install_steps};
use gp247_front::install_sample::{HomeBlock, add_home_block, add_menu_link, refresh_content};
use laravel::config::Config;

use crate::compat_foundation::infrastructure::currency_seed::seed_currencies;
use crate::payment_request::infrastructure::seed::seed_payment_request;
use crate::shop_address::infrastructure::seed::seed_shop_address;
use crate::shop_admin::infrastructure::seed::seed_settings_and_labels;
use crate::shop_admin::infrastructure::seed_order::seed_order_statuses;
use crate::shop_shipping::infrastructure::seed::seed_shop_shipping;
use crate::storefront::application::display_currency::CURRENCY_GROUP;
use crate::storefront::infrastructure::contributor::HOME_PRODUCTS_BLOCK;
use crate::storefront::infrastructure::routes::product_list_url;
use crate::storefront::infrastructure::seed::seed_storefront;

/// Declares the shop's install steps; runs in the provider's `config` hook.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub fn declare(config: &mut Config) {
    install_steps(config)
        .add(Arc::new(Currencies))
        .add(Arc::new(OrderStatuses))
        .add(Arc::new(AdminSettings))
        .add(Arc::new(AddressLabels))
        .add(Arc::new(ShippingLabels))
        .add(Arc::new(PaymentRequests))
        .add(Arc::new(StorefrontTexts))
        .add(Arc::new(SampleContent));
}

/// Default currencies.
struct Currencies;

impl InstallStep for Currencies {
    fn name(&self) -> &'static str {
        "shop.currencies"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(seed_currencies())
    }

    fn refresh(&self) -> RefreshFuture<'_> {
        Box::pin(async {
            CacheStoreVersion.bump(CURRENCY_GROUP).await?;
            Ok(())
        })
    }
}

/// Order, payment and shipping statuses. Administrators can delete them, so no update brings them back.
struct OrderStatuses;

impl InstallStep for OrderStatuses {
    fn name(&self) -> &'static str {
        "shop.order_statuses"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(seed_order_statuses())
    }
}

/// Settings and labels of the shop's admin screens.
struct AdminSettings;

impl InstallStep for AdminSettings {
    fn name(&self) -> &'static str {
        "shop.admin"
    }

    fn kind(&self) -> StepKind {
        StepKind::Converge
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async {
            let added = seed_settings_and_labels().await?;
            Ok(added.config + added.translations)
        })
    }
}

/// Labels of address forms and their providers.
struct AddressLabels;

impl InstallStep for AddressLabels {
    fn name(&self) -> &'static str {
        "shop.address"
    }

    fn kind(&self) -> StepKind {
        StepKind::Converge
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(seed_shop_address())
    }
}

/// Labels of shipping.
struct ShippingLabels;

impl InstallStep for ShippingLabels {
    fn name(&self) -> &'static str {
        "shop.shipping"
    }

    fn kind(&self) -> StepKind {
        StepKind::Converge
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(seed_shop_shipping())
    }
}

/// Permissions, the switch and the labels of payment requests.
struct PaymentRequests;

impl InstallStep for PaymentRequests {
    fn name(&self) -> &'static str {
        "shop.payment_request"
    }

    fn kind(&self) -> StepKind {
        StepKind::Converge
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async {
            let added = seed_payment_request().await?;
            Ok(added.permissions + added.config + added.translations)
        })
    }
}

/// Texts of the storefront's customer pages and messages; new ones come with updates.
struct StorefrontTexts;

impl InstallStep for StorefrontTexts {
    fn name(&self) -> &'static str {
        "shop.storefront"
    }

    fn kind(&self) -> StepKind {
        StepKind::Converge
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(seed_storefront())
    }
}

/// Menu link to all products and the newest products on the home page. The owner may delete both, so no update brings
/// them back.
struct SampleContent;

impl InstallStep for SampleContent {
    fn name(&self) -> &'static str {
        "shop.sample_content"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, context: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async {
            if !context.sample_content {
                return Ok(0);
            }
            let mut added = add_home_block(HomeBlock {
                view: HOME_PRODUCTS_BLOCK,
                name: "New products",
                position: "bottom",
                sort: 5,
            })
            .await?;
            // WHY optional: an application may leave the shop's pages out.
            if let Some(url) = product_list_url() {
                added += add_menu_link("front.all_product", &url, 1).await?;
            }
            Ok(added)
        })
    }

    fn refresh(&self) -> RefreshFuture<'_> {
        Box::pin(refresh_content())
    }
}
