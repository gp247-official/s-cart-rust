//! What a capability adapter sees of a running external service (P2): its key and a `call` that goes through the
//! signing client, with the shared key read from the configuration secrets and every outcome counted by the
//! circuit breaker. Adapters never see the URL policy or the key.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-external-service-client
// @aidlc-adr ADR-plugin-manager-capability-registry

use super::active::ServiceEndpoint;
use super::service_client::{ExternalServiceClient, ServiceCall, ServiceCallError, ServiceResponse, ServiceTarget};
use super::service_health::record_call;
use super::service_records::secret_config_key;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::store_id::StoreId;

/// A running external service, as handed to capability adapters.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceHandle {
    key: String,
    endpoint: ServiceEndpoint,
}

impl ServiceHandle {
    /// Handle of service `key` reached at `endpoint`.
    pub fn new(key: &str, endpoint: &ServiceEndpoint) -> Self {
        Self {
            key: key.to_string(),
            endpoint: endpoint.clone(),
        }
    }

    /// The service key (`configKey`).
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Sends `call` to the service and counts the outcome against its circuit.
    ///
    /// # Errors
    ///
    /// [`ServiceCallError`]; `Unreachable` as well when the shared key cannot be read.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
    pub async fn call(&self, call: ServiceCall) -> Result<ServiceResponse, ServiceCallError> {
        let target = self.target().await?;
        let client = laravel::resolve::<ExternalServiceClient>()
            .await
            .map_err(|_| ServiceCallError::Unreachable)?;
        let result = client.send(&target, &call).await;
        record_call(&self.key, &result).await;
        result
    }

    /// The target with its shared key.
    async fn target(&self) -> Result<ServiceTarget, ServiceCallError> {
        let secret = read_secret(&self.key).await.ok_or(ServiceCallError::Unreachable)?;
        Ok(ServiceTarget::new(
            &self.key,
            &self.endpoint.base_url,
            self.endpoint.allow_private_network,
            secret,
        ))
    }
}

/// The decrypted shared key of service `key`, when it can be read.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub async fn read_secret(key: &str) -> Option<String> {
    let repository = laravel::resolve::<CoreConfigRepository>().await.ok()?;
    match repository.get(&StoreId::global(), &secret_config_key(key)).await {
        Ok(Some(secret)) if !secret.is_empty() => Some(secret),
        Ok(_) => {
            tracing::error!(service = key, "the shared key of a service is missing or unreadable");
            None
        }
        Err(error) => {
            tracing::error!(%error, service = key, "the shared key of a service cannot be read");
            None
        }
    }
}
