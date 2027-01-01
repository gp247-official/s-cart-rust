//! Store context middleware: every request is bound to exactly one store, picked from its host
//! (ADR-compat-foundation-store-resolution-by-host).
//!
//! `X-Forwarded-Host` only counts when the request comes from a proxy listed in `GP247_TRUSTED_PROXIES`;
//! the framework strips forwarding headers from every other address before this middleware runs.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-003
// @aidlc-story US-CMP-forwarded-host-ignored
// @aidlc-story US-CMP-store-id-string-binding
// @aidlc-adr ADR-compat-foundation-store-resolution-by-host

use laravel::context;
use laravel::http::{Next, Request, Response, middleware};

use super::provider::CoreConfig;
use crate::compat_foundation::application::change_origin::{ChangeOrigin, Source};
use crate::compat_foundation::application::store_directory::StoreHosts;
use crate::kernel::StoreId;

/// Context key holding the current store id (visible in logs, carried into queued jobs).
pub const STORE_CONTEXT_KEY: &str = "store_id";

/// Host resolver shared by every request of the process.
pub type CoreStoreHosts = StoreHosts;

/// Builds the process-wide host resolver from the core configuration.
pub fn store_hosts(config: &CoreConfig) -> CoreStoreHosts {
    StoreHosts::new(config.config_check_interval_ms)
}

/// Host of `APP_URL`, answered by the root store.
fn root_host() -> String {
    laravel::config().section::<laravel::config::app::App>().url.clone()
}

/// Binds the request to its store, or answers `400 Bad Request` when the host belongs to no store.
///
/// AI-DLC: unit compat-foundation · story US-CMP-003
#[middleware]
pub async fn store_context(request: Request, next: Next) -> laravel::Result<Response> {
    let host = request.host();
    let hosts = laravel::resolve::<CoreStoreHosts>().await?;
    let Some(store_id) = hosts.resolve(&host, Some(&root_host())).await? else {
        // WHY: debug, not info — scanners send arbitrary hosts all day and must not flood the log.
        tracing::debug!(%host, "refusing request for a host that belongs to no store");
        laravel::abort!(400);
    };
    context::add(STORE_CONTEXT_KEY, store_id.as_str().to_string());
    let config = laravel::config();
    let admin = &config.section::<CoreConfig>().admin_prefix;
    ChangeOrigin::begin(Source::of_path(request.path(), admin));
    Ok(next.run(request).await)
}

/// Store of the current request or job, when one was bound by [`store_context`].
///
/// AI-DLC: unit compat-foundation · story US-CMP-store-id-string-binding
pub fn current_store() -> Option<StoreId> {
    context::get::<String>(STORE_CONTEXT_KEY).and_then(|id| StoreId::parse(&id).ok())
}

/// Entries that would trust every client, letting anyone pick the store with `X-Forwarded-Host`.
const CATCH_ALL_PROXIES: [&str; 3] = ["*", "0.0.0.0/0", "::/0"];

/// Splits `GP247_TRUSTED_PROXIES` (comma separated IPs / CIDRs) into entries.
///
/// Errors: the first catch-all entry (`*`, `0.0.0.0/0`, `::/0`); the caller then trusts no proxy.
///
/// AI-DLC: unit compat-foundation · story US-CMP-forwarded-host-ignored
pub fn trusted_proxy_list(raw: &str) -> Result<Vec<String>, String> {
    let entries: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect();
    match entries.iter().find(|entry| CATCH_ALL_PROXIES.contains(&entry.as_str())) {
        Some(entry) => Err(entry.clone()),
        None => Ok(entries),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusted_proxies_are_read_from_a_comma_separated_list() {
        assert_eq!(trusted_proxy_list(""), Ok(Vec::<String>::new()));
        assert_eq!(
            trusted_proxy_list(" 127.0.0.1 , 172.16.0.0/12,,"),
            Ok(vec!["127.0.0.1".to_string(), "172.16.0.0/12".to_string()])
        );
    }

    #[test]
    fn a_catch_all_entry_is_refused() {
        for raw in ["*", "10.0.0.1, 0.0.0.0/0", "::/0"] {
            assert!(trusted_proxy_list(raw).is_err(), "{raw}");
        }
    }
}
