//! What installing and updating S-Cart brings for the ProductRating plugin: its admin and storefront texts, added when
//! missing at every install and update (texts the owner changed stay as they are).
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-admin-config
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-adr ADR-installer-deploy-install-step-registry

use std::sync::Arc;

use gp247_core::installer_deploy::{InstallContext, InstallStep, StepFuture, StepKind, install_steps};
use laravel::config::Config;

/// Declares the plugin's install step; runs in the provider's `config` hook.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-admin-config
pub fn declare(config: &mut Config) {
    install_steps(config).add(Arc::new(Labels));
}

/// The texts of the plugin.
struct Labels;

impl InstallStep for Labels {
    fn name(&self) -> &'static str {
        "product_rating.labels"
    }

    fn kind(&self) -> StepKind {
        // WHY converge: a new release brings new texts; only missing rows are added.
        StepKind::Converge
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(crate::infrastructure::seed::seed_texts())
    }
}
