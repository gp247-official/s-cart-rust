//! Tells every running process to reload what install steps of any crate commonly write.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-adr ADR-installer-deploy-install-step-registry

use crate::compat_foundation::application::cache_version::{CacheStoreVersion, config_group};
use crate::compat_foundation::application::translation::LANG_GROUP;
use crate::kernel::StoreId;
use crate::rbac::application::snapshot::RBAC_GROUP;

/// Moves the versions of labels, roles and the settings of the global and root stores.
///
/// WHY after the commit: with the cache outside the database, a version moved inside the transaction lets another
/// process reload the old rows and keep them under the new version. A failure is logged: the data is in place and the
/// caches expire on their own.
pub async fn refresh_shared_caches() {
    let groups = [
        LANG_GROUP.to_string(),
        RBAC_GROUP.to_string(),
        config_group(&StoreId::global()),
        config_group(&StoreId::root()),
    ];
    for group in groups {
        if let Err(error) = CacheStoreVersion.bump(&group).await {
            tracing::warn!(%group, %error, "caches not refreshed");
        }
    }
}
