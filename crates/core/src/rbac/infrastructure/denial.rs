//! What an admin request refused by RBAC receives: the admin home sends an administrator without the dashboard
//! permission to `default`; JSON clients get `403 {"code":"forbidden"}`; everyone else the Inertia refusal page.
//! Every refusal is logged and dispatched as [`AdminAccessDenied`].
// @aidlc-unit rbac
// @aidlc-story US-RBAC-001
// @aidlc-story US-rbac-handler-authorization
// @aidlc-adr ADR-rbac-admin-route-fence

use laravel::http::{IntoResponse, Request, Response, StatusCode};
use laravel::inertia::{self, props};
use laravel::prelude::*;

use super::events::AdminAccessDenied;
use super::handlers::landing;
use crate::admin_shell::domain::admin_path::AdminPath;
use crate::admin_shell::domain::operation_log::SecretNames;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::rbac::domain::decision::Reason;

/// Marks the answer to a refused request, already announced with [`AdminAccessDenied`]: the operation log must not record
/// it a second time.
#[derive(Debug, Clone, Copy)]
pub struct Refused;

/// Records the refusal (log + event) and builds the response for `admin`; a guest gets a bare `403`.
///
/// # Errors
///
/// A guest is refused with the `403` error; a URL for the landing page cannot be built.
///
/// AI-DLC: unit rbac · story US-RBAC-001
pub async fn refuse(
    request: &Request,
    admin: Option<&AdminUser>,
    path: Option<&AdminPath>,
    reason: &Reason,
) -> laravel::Result<Response> {
    announce(request, admin, reason).await;
    if admin.is_none() {
        return Err(laravel::abort(403));
    }
    let method = request.method().as_str().to_string();
    let mut response = answer(request, path, reason, method)?;
    response.extensions_mut().insert(Refused);
    Ok(response)
}

/// Logs the refusal of `request` and tells whoever listens; the caller answers it.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
pub(crate) async fn announce(request: &Request, admin: Option<&AdminUser>, reason: &Reason) {
    let method = request.method().as_str().to_string();
    let route = request.current_route();
    let shown = SecretNames::new("", []).scrub_path(request.path(), route.map(|route| route.uri()));
    tracing::info!(
        admin = admin.map(|admin| admin.id.as_str()),
        %method,
        path = %shown,
        reason = %reason.code(),
        "admin request refused"
    );
    let event = AdminAccessDenied {
        admin_id: admin.map(|admin| admin.id.clone()),
        method,
        path: shown,
        ip: request.ip().to_string(),
        user_agent: request.header("user-agent").unwrap_or_default().to_string(),
        reason: reason.code(),
    };
    // WHY: a failing listener (activity log, alerting) must not turn a refusal into a 500.
    if let Err(error) = event.dispatch().await {
        laravel::report(error);
    }
}

/// What the refused administrator sees.
fn answer(request: &Request, path: Option<&AdminPath>, reason: &Reason, method: String) -> laravel::Result<Response> {
    let home = path.is_some_and(|path| path.as_str().is_empty());
    if home && matches!(reason, Reason::NoPermission) {
        return Ok(redirect!(landing::show_default).into_response());
    }
    if request.header("X-Inertia").is_none() && request.wants_json() {
        return Ok((StatusCode::FORBIDDEN, Json(serde_json::json!({ "code": "forbidden" }))).into_response());
    }
    let page = inertia::render(
        "core::Deny",
        props! { "path" => request.path().to_string(), "method" => method },
    );
    Ok(page.with_status(StatusCode::FORBIDDEN).into_response())
}
