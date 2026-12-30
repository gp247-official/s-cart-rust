//! Route guard of bundled plugins (P4): a route of a plugin that is off for the request's store answers `404`, as
//! if it did not exist; the check reads the running-extension snapshot, never the database
//! (ADR-plugin-manager-bundled-plugin-toggle §6).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-plugin-manager-bundled-plugin-toggle

use laravel::http::{Next, Request, Response, middleware};

use crate::admin_shell::application::store_scoped::AdminStore;
use crate::compat_foundation::infrastructure::store_context::current_store;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::application::active::ActiveExtensions;
use crate::plugin_manager::domain::tier::ExtensionGroup;

/// The extension a route belongs to.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionRoute {
    /// Group (`Plugins` for bundled plugins).
    pub group: ExtensionGroup,
    /// Key (`configKey`).
    pub key: String,
}

impl ExtensionRoute {
    /// A route of plugin `key`.
    pub fn plugin(key: impl Into<String>) -> Self {
        Self {
            group: ExtensionGroup::Plugins,
            key: key.into(),
        }
    }
}

/// Store the request works on: the admin store on admin routes, the storefront store otherwise, the root store
/// when neither was bound.
fn request_store(request: &Request) -> StoreId {
    request
        .extension::<AdminStore>()
        .map(|scope| scope.store().clone())
        .or_else(current_store)
        .unwrap_or_else(StoreId::root)
}

/// Lets the request through only when the extension of the route runs for its store; `404` otherwise. Use as
/// `.middleware(extension_enabled(ExtensionRoute::plugin("AddressVN")))`.
///
/// # Errors
///
/// `404` when the extension is off or unknown; container failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
#[middleware]
pub async fn extension_enabled(request: Request, next: Next, route: ExtensionRoute) -> laravel::Result<Response> {
    let store = request_store(&request);
    let active = laravel::resolve::<ActiveExtensions>().await?;
    let snapshot = active.current().await;
    laravel::abort_unless(snapshot.is_enabled(route.group, &route.key, &store), 404)?;
    Ok(next.run(request).await)
}
