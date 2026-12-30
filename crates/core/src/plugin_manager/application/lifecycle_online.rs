//! The way of a marketplace download into the lifecycle service: the pipeline of an upload, plus the two promises
//! only a download makes — the marketplace signed it, and it is the extension that was asked for.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

use std::path::PathBuf;

use super::lifecycle::{ExtensionLifecycle, LifecycleResult, PackageSource, Staged};
use super::records::Actor;
use crate::plugin_manager::domain::tier::ExtensionGroup;

/// What a download must turn out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Expected {
    /// Group asked for.
    pub group: ExtensionGroup,
    /// Key asked for.
    pub key: String,
}

impl ExtensionLifecycle {
    /// Stages the zip downloaded for `(group, key)`: as [`Self::stage`], accepted only when a marketplace key
    /// signed it and its manifest names that extension.
    ///
    /// # Errors
    ///
    /// As [`Self::stage`]; `signature_untrusted` for another publisher's key, `key_mismatch` for another extension.
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-002
    pub(super) async fn stage_from_marketplace(
        &self,
        zip: PathBuf,
        group: ExtensionGroup,
        key: &str,
        actor: &Actor,
    ) -> LifecycleResult<Staged> {
        let expected = Expected {
            group,
            key: key.to_string(),
        };
        self.stage_expecting(PackageSource::Zip(zip), Some(&expected), actor)
            .await
    }
}
