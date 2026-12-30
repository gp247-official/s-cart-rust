//! Middleware every admin route passes through (ADR-admin-shell-admin-authentication decision 6,
//! ADR-admin-shell-admin-store-scope, ADR-rbac-admin-route-fence): RBAC authorization, the forced password change and
//! the store the administrator works on.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-007
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-story US-admin-shell-store-scoped-resource
// @aidlc-adr ADR-admin-shell-admin-authentication
// @aidlc-adr ADR-admin-shell-admin-store-scope

use laravel::auth::Auth;
use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::http::{IntoResponse, Next, Request, Response, middleware};
use laravel::prelude::*;

use super::handlers::auth;
use super::models::AdminUser;
use crate::admin_shell::domain::admin_path::AdminPath;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::rbac::application::access::AdminAccess;
use crate::rbac::domain::decision::Decision;
use crate::rbac::infrastructure::denial::refuse;

/// Admin paths a signed-in administrator who must change the password may still open.
const PASSWORD_CHANGE_PATHS: [&str; 2] = ["auth/change-password", "auth/logout"];

/// The admin path of `request_path` below `prefix`, or `None` when it is outside the admin area or not a
/// well-formed admin path (which is then refused).
pub(crate) fn admin_path_of(prefix: &str, request_path: &str) -> Option<AdminPath> {
    let rest = if prefix.is_empty() {
        request_path
    } else {
        request_path.strip_prefix(prefix)?
    };
    if !(rest.is_empty() || rest.starts_with('/')) {
        return None;
    }
    AdminPath::parse(rest).ok()
}

/// The admin path of the current request.
fn current_admin_path(request: &Request) -> Option<AdminPath> {
    let config = laravel::config();
    let prefix = normalize_prefix(&config.section::<CoreConfig>().admin_prefix);
    admin_path_of(&prefix, request.path())
}

/// Refuses an admin request RBAC does not allow (ADR-rbac-admin-route-fence): the path must be declared to the
/// registry (or public), the action fences must not veto it, and the administrator's roles and permissions must
/// grant it. Guests reach this middleware only on the guest routes, where every path must be public. An account
/// locked while its session was live is signed out and sent to the sign-in screen instead of meeting 403
/// everywhere.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots · unit rbac · story US-rbac-handler-authorization
#[middleware]
pub async fn admin_authorize(auth: Auth<AdminUser>, request: Request, next: Next) -> laravel::Result<Response> {
    let user = auth.user().await?;
    if let Some(locked) = user.as_ref().filter(|user| !user.is_active()) {
        tracing::info!(admin = %locked.id, "locked administrator signed out");
        auth.logout().await?;
        return Ok(redirect!(auth::show_login).into_response());
    }
    let path = current_admin_path(&request);
    let template = request.current_route().map(|route| route.uri().to_string());
    let access = AdminAccess::for_user(user.as_ref()).await?;
    let decision = access
        .check(
            user.as_ref(),
            request.method().as_str(),
            path.as_ref(),
            template.as_deref(),
        )
        .await?;
    match decision {
        Decision::Allow(_) => Ok(next.run(request).await),
        Decision::Deny(reason) => refuse(&request, user.as_ref(), path.as_ref(), &reason).await,
    }
}

/// Sends an administrator who must choose a new password to the change-password screen before any other
/// admin screen opens.
///
/// AI-DLC: unit admin-shell · story US-AUI-007
#[middleware]
pub async fn require_password_change(request: Request, next: Next) -> laravel::Result<Response> {
    let exempt = current_admin_path(&request).is_some_and(|path| PASSWORD_CHANGE_PATHS.contains(&path.as_str()));
    if !exempt
        && request
            .user::<AdminUser>()
            .await?
            .is_some_and(|user| user.must_change_password())
    {
        return Ok(redirect!(auth::show_change_password).into_response());
    }
    Ok(next.run(request).await)
}

pub use crate::admin_shell::application::store_scoped::AdminStore;

/// Binds the admin request to its store. Without multi-store it is always the root store, with no query.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-store-scoped-resource
#[middleware]
pub async fn admin_store_scope(mut request: Request, next: Next) -> Response {
    // WHY: multi-store comes with the shop's store plugin; until then nothing may pick another store.
    request.extensions_mut().insert(AdminStore::root());
    next.run(request).await
}

impl<S: Send + Sync> FromRequestParts<S> for AdminStore {
    type Rejection = laravel::Error;

    /// The store bound by [`admin_store_scope`]; a route outside the admin group has none (a wiring error).
    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts.extensions.get::<Self>().cloned().ok_or_else(|| {
            tracing::error!("AdminStore taken by a handler that is not mounted with `mount_admin`");
            laravel::abort(500)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::StoreId;

    #[test]
    fn request_paths_map_to_admin_paths_below_the_prefix_only() {
        let path = |prefix, request| admin_path_of(prefix, request).map(|p| p.as_str().to_string());
        assert_eq!(path("/gp247_admin", "/gp247_admin").as_deref(), Some(""));
        assert_eq!(
            path("/gp247_admin", "/gp247_admin/password_policy/admin").as_deref(),
            Some("password_policy/admin")
        );
        assert_eq!(path("/gp247_admin", "/gp247_adminx/config"), None);
        assert_eq!(path("/gp247_admin", "/other"), None);
        assert_eq!(
            path("/gp247_admin", "/gp247_admin/a/../b"),
            None,
            "malformed paths are refused"
        );
        assert_eq!(path("", "/config").as_deref(), Some("config"));
    }

    #[test]
    fn the_root_store_is_the_only_store_without_multi_store() {
        let store = AdminStore::root();
        assert!(store.is_root());
        assert!(!store.scope_active());
        assert_eq!(store.store(), &StoreId::root());
    }
}
