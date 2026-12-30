//! Trusted publisher keys through the lifecycle service: adding and revoking are logged like every other
//! extension operation (ADR-plugin-manager-package-signature-checksum).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-package-signature-checksum

use super::lifecycle::ExtensionLifecycle;
use super::lifecycle_support::{LifecycleError, LifecycleResult, log_outcome};
use super::records::Actor;
use super::trusted_keys::{add_key, revoke_key};

impl ExtensionLifecycle {
    /// Trusts a public key (base64).
    ///
    /// # Errors
    ///
    /// Invalid key or label, or a key already known.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
    pub async fn add_key(&self, public_key: &str, label: &str, actor: &Actor) -> LifecycleResult<String> {
        let result = match add_key(public_key, label, actor.admin_id.as_deref()).await {
            Ok(Ok(id)) => Ok(id),
            Ok(Err(problem)) => Err(problem.into()),
            Err(error) => Err(LifecycleError::Failed(error)),
        };
        let id = result.as_ref().map(String::as_str).unwrap_or_default().to_string();
        log_outcome(actor, "key_added", ("", &id, None), None, &result).await;
        result
    }

    /// Revokes a trusted key; packages it signed can no longer be installed or rolled back to.
    ///
    /// # Errors
    ///
    /// `not_found` for an unknown or already revoked key.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
    pub async fn revoke_key(&self, id: &str, actor: &Actor) -> LifecycleResult<()> {
        let result = match revoke_key(id, actor.admin_id.as_deref()).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(problem)) => Err(problem.into()),
            Err(error) => Err(LifecycleError::Failed(error)),
        };
        log_outcome(actor, "key_revoked", ("", id, None), None, &result).await;
        result
    }
}
