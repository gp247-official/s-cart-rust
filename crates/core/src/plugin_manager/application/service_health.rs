//! Health of external service plugins (P2) and their circuit breaker: failures are counted in the shared cache;
//! reaching the threshold opens the circuit in the database (once, conditionally) and bumps the `extensions`
//! version so every process stops offering the service within a second; the first healthy check closes it again
//! (ADR-plugin-manager-service-registration-and-health §5–§6).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-service-registration-and-health

use laravel::cache;
use laravel::prelude::*;
use serde::Deserialize;

use super::active::ActiveExtensions;
use super::config::PluginManagerConfig;
use super::events::{ExtensionChanged, announce_changed};
use super::records::{Actor, LogEntry, all_records, announce_change, write_log};
use super::service_client::{ExternalServiceClient, ServiceCall, ServiceCallError, ServiceResponse, ServiceTarget};
use super::service_handle::read_secret;
use super::service_records::{HealthRecord, find_service, move_circuit, record_health};
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::domain::circuit::{Circuit, Transition, after_failure, after_health_success};
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use crate::plugin_manager::domain::version::Version;

/// Path of the health endpoint under a service's base URL.
pub const HEALTH_PATH: &str = "/health";
/// Time limit of a health check, in milliseconds.
pub const HEALTH_TIMEOUT_MS: u64 = 5000;
/// Minutes a failure is remembered by the counter.
const FAILURE_WINDOW_MINUTES: i64 = 10;

/// Cache key of the failure counter of `key`.
fn failure_counter(key: &str) -> String {
    format!("gp247:ext:svc:{key}:fail")
}

/// Answer of `/health`.
#[derive(Debug, Deserialize)]
struct HealthAnswer {
    status: String,
    #[serde(default)]
    version: Option<String>,
}

/// Result of one health check.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthOutcome {
    /// The service answered `ok`, reporting this manifest version.
    Healthy {
        /// Version reported.
        version: Option<String>,
    },
    /// The service failed with this code.
    Failing {
        /// Failure code.
        code: String,
    },
    /// No such registered service, or its key cannot be read.
    Unknown,
}

/// Failures that open the circuit (configured threshold).
fn threshold() -> u32 {
    laravel::config().section::<PluginManagerConfig>().failure_threshold
}

/// Counts the outcome of a call against the circuit of `key`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub async fn record_call(key: &str, result: &Result<ServiceResponse, ServiceCallError>) {
    match result {
        Ok(_) => reset_failures(key).await,
        Err(error) => {
            if error.outcome().is_some_and(|o| o.counts_as_failure()) {
                count_failure(key, error.code()).await;
            }
        }
    }
}

/// Forgets the failures of `key`.
async fn reset_failures(key: &str) {
    if let Err(error) = cache::forget(&failure_counter(key)).await {
        tracing::warn!(%error, service = key, "could not reset the failure counter of a service");
    }
}

/// Adds one failure to `key` and opens its circuit at the threshold.
async fn count_failure(key: &str, code: &str) {
    let failures = match cache::increment_or_add(&failure_counter(key), 1, FAILURE_WINDOW_MINUTES.minutes()).await {
        Ok(count) => count,
        Err(error) => {
            tracing::warn!(%error, service = key, "could not count a service failure");
            return;
        }
    };
    if after_failure(Circuit::Closed, failures, threshold()) == Transition::Open {
        move_and_announce(key, Circuit::Open, Some(code)).await;
    }
}

/// Moves the circuit of `key`; when this call changed it, announces the change, logs it and fires the event.
async fn move_and_announce(key: &str, to: Circuit, code: Option<&str>) {
    match move_circuit(key, to, code).await {
        Ok(true) => {
            announce_change(&[StoreId::global()]).await;
            // WHY: this process stops offering the service at once; others follow the bumped version.
            if let Ok(active) = laravel::resolve::<ActiveExtensions>().await {
                active.expire();
            }
            let action = if to == Circuit::Open {
                "service_down"
            } else {
                "service_up"
            };
            write_log(
                &Actor::cli(),
                LogEntry {
                    action,
                    group: ExtensionGroup::Plugins.as_str(),
                    key,
                    version: None,
                    store: None,
                    outcome: "ok",
                    code,
                    detail: None,
                },
            )
            .await;
            announce_changed(ExtensionChanged {
                group: ExtensionGroup::Plugins.as_str().to_string(),
                key: key.to_string(),
                action: action.to_string(),
                from_version: None,
                to_version: None,
            })
            .await;
            if to == Circuit::Open {
                tracing::warn!(service = key, code, "a service failed repeatedly and is hidden");
            } else {
                tracing::info!(service = key, "a service answers again and is offered again");
            }
        }
        Ok(false) => {}
        Err(error) => tracing::error!(%error, service = key, "could not move the circuit of a service"),
    }
}

/// Checks the health of service `key` now: `GET /health`, then counts the outcome and moves the circuit.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub async fn check_service(key: &str) -> HealthOutcome {
    let (Ok(Some(row)), Some(secret)) = (find_service(key).await, read_secret(key).await) else {
        return HealthOutcome::Unknown;
    };
    let Ok(client) = laravel::resolve::<ExternalServiceClient>().await else {
        return HealthOutcome::Unknown;
    };
    let target = ServiceTarget::new(key, &row.base_url, row.allow_private_network, secret);
    let call = ServiceCall::get(HEALTH_PATH).timeout_ms(HEALTH_TIMEOUT_MS);
    // WHY no retry: the schedule itself is the retry, and a failing service must not be hammered.
    let call = ServiceCall {
        idempotent: false,
        ..call
    };
    let result = client.send(&target, &call).await;
    let answer = result
        .as_ref()
        .ok()
        .and_then(|r| serde_json::from_value::<HealthAnswer>(r.body.clone()).ok())
        .filter(|a| a.status == "ok");
    match answer {
        Some(answer) => {
            // WHY validated: the version comes from the service and must fit the column (and be a version).
            let version = answer
                .version
                .as_deref()
                .filter(|v| v.len() <= 32)
                .and_then(Version::parse)
                .map(|v| v.as_str().to_string());
            let healthy = HealthRecord {
                ok: true,
                error: None,
                reported_version: version.as_deref(),
            };
            if let Err(error) = record_health(key, &healthy).await {
                tracing::warn!(%error, service = key, "could not store a health result");
            }
            reset_failures(key).await;
            if after_health_success(row.circuit()) == Transition::Close {
                move_and_announce(key, Circuit::Closed, None).await;
            }
            HealthOutcome::Healthy { version }
        }
        None => {
            let code = match &result {
                Ok(_) => "service_unhealthy",
                Err(error) => error.code(),
            };
            let failure = HealthRecord {
                ok: false,
                error: Some(code),
                reported_version: None,
            };
            if let Err(error) = record_health(key, &failure).await {
                tracing::warn!(%error, service = key, "could not store a health result");
            }
            count_failure(key, code).await;
            HealthOutcome::Failing { code: code.to_string() }
        }
    }
}

/// Checks every activated service (the scheduled task); returns how many were checked.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub async fn check_all_services() -> usize {
    let records = match all_records().await {
        Ok(records) => records,
        Err(error) => {
            tracing::error!(%error, "service health checks cannot read the extension records");
            return 0;
        }
    };
    let keys: Vec<String> = records
        .into_iter()
        .filter(|r| r.tier() == Some(Tier::Service) && r.active().is_some())
        .map(|r| r.key)
        .collect();
    for key in &keys {
        check_service(key).await;
    }
    keys.len()
}
