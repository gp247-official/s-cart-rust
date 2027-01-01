//! What a request to the administrators' API passes once its token is recognized: an active account that owes no new password,
//! the permission of the admin screen the route stands for, the store it works on, and the operation log — reads included,
//! because a token can read every customer of the shop.
// @aidlc-unit compat-foundation
// @aidlc-story US-RBAC-api-route-permission
// @aidlc-story US-CMP-api-admin-store-scope
// @aidlc-story US-CMP-api-admin-access-log
// @aidlc-adr ADR-compat-foundation-api-route-seam

use laravel::auth::Auth;
use laravel::http::{Next, Request, Response, middleware};

use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::domain::admin_path::AdminPath;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::admin_shell::infrastructure::record_operation::{record_denied, recorded};
use crate::compat_foundation::application::api::failure::ApiFailure;
use crate::rbac::application::access::AdminAccess;
use crate::rbac::domain::api_access::{ApiRouteAccess, api_route_access};
use crate::rbac::domain::decision::{Decision, Reason};
use crate::rbac::domain::http_uri::AccessMethod;
use crate::rbac::infrastructure::denial::{Refused, announce};

/// The one route an account that owes a new password may still call.
const SIGN_OUT: &str = "/api/v2/core/logout";
/// Why the log says nothing of its request was done.
const PASSWORD_CHANGE: &str = "password_change_required";

/// Lets a signed-in administrator through and records what they ask for.
///
/// # Errors
///
/// `401` when nobody is signed in; `403 password_change_required`.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-access-log
#[middleware]
pub async fn api_administrator(auth: Auth<AdminUser>, request: Request, next: Next) -> laravel::Result<Response> {
    let Some(user) = auth.user().await? else {
        return Err(ApiFailure::UNAUTHENTICATED.into_error());
    };
    if user.must_change_password() && request.path() != SIGN_OUT {
        record_denied(&user, &request, PASSWORD_CHANGE).await;
        return Err(ApiFailure::PASSWORD_CHANGE.into_error());
    }
    Ok(recorded(&user, request, next, None).await)
}

/// Lets an administrator through who may do on the admin screen what the route does, and binds the store they work on.
///
/// # Errors
///
/// Database failures. A refusal is an answer, not an error, so the log knows it was announced already.
///
/// AI-DLC: unit rbac · story US-RBAC-api-route-permission
#[middleware]
pub async fn api_screen_permission(
    auth: Auth<AdminUser>,
    mut request: Request,
    next: Next,
    access: ApiRouteAccess,
) -> laravel::Result<Response> {
    let user = auth.user().await?;
    let declared = api_route_access(Some(&access));
    let path = declared.and_then(|(_, path)| AdminPath::parse(path).ok());
    // WHY the method too: a route that writes needs the right to write, even when its crate declared it as one that reads.
    let method = match declared {
        Some((AccessMethod::Read, _)) if request.method().is_safe() => "GET",
        _ => "POST",
    };
    let decision = AdminAccess::for_user(user.as_ref())
        .await?
        .check(user.as_ref(), method, path.as_ref(), None)
        .await?;
    if let Decision::Deny(reason) = decision {
        return Ok(refused(&request, user.as_ref(), &reason).await);
    }
    // WHY the root store: without multi-store there is no other. A store plugin binds here what it binds for the screens.
    request.extensions_mut().insert(AdminStore::root());
    Ok(next.run(request).await)
}

/// Announces the refusal and answers it.
pub(crate) async fn refused(request: &Request, user: Option<&AdminUser>, reason: &Reason) -> Response {
    announce(request, user, reason).await;
    let mut response = ApiFailure::FORBIDDEN.into_response();
    response.extensions_mut().insert(Refused);
    response
}
