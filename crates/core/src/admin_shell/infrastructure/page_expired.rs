//! A form posted after its CSRF token expired (`TokenMismatch`, `403`): Inertia visits go back to the form with a
//! translated notice instead of the refusal page, which would wrongly tell the administrator they lack permission.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-006

use laravel::container::Registrar;
use laravel::http::middleware::TokenMismatch;
use laravel::prelude::*;

use super::shared_props::is_admin_path;
use crate::admin_shell::application::translator::trans;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;

/// Session flash key set by the renderer; the next admin page turns it into the translated status message.
pub const PAGE_EXPIRED_FLASH: &str = "gp247_page_expired";
/// Translation key of the notice.
pub const PAGE_EXPIRED_KEY: &str = "admin.page_expired";

/// Registers the `TokenMismatch` renderer for admin pages; an application's own renderer for the same error takes
/// precedence.
///
/// AI-DLC: unit admin-shell · story US-AUI-006
pub fn register(app: &mut Registrar) {
    app.errors().render(|_: &TokenMismatch, request, _| {
        // WHY: only Inertia visits are redirected; JSON clients and cross-site form posts keep the `403` (with the
        // framework's `X-CSRF-Error` header), and other `403` errors such as RBAC refusals never reach this renderer.
        request.header("X-Inertia")?;
        // WHY: only admin pages show the notice; elsewhere the framework's error page at least tells the user.
        let config = laravel::config();
        let prefix = normalize_prefix(&config.section::<CoreConfig>().admin_prefix);
        if !is_admin_path(&prefix, request.path()) {
            return None;
        }
        // WHY: `303` makes the browser follow with GET; Inertia's own 302→303 conversion has not run yet. The notice
        // is a flag, not text: the admin language is chosen later, by the shared props of the next page.
        Some(Redirect::back().status(303).with(PAGE_EXPIRED_FLASH, true))
    });
}

/// The translated notice for the page rendered right after the renderer's redirect, read from the flag it flashed.
///
/// WHY a prop and not `inertia::flash`: shared props are built before the page's Inertia context exists, so the
/// notice is shared as `pageExpired` and the admin pages show it where they show the flashed status.
///
/// # Errors
///
/// The translation store cannot be resolved.
///
/// AI-DLC: unit admin-shell · story US-AUI-006
pub async fn notice(request: &Request) -> laravel::Result<Option<String>> {
    let expired = request
        .session()
        .ok()
        .and_then(|session| session.get::<bool>(PAGE_EXPIRED_FLASH))
        .unwrap_or(false);
    if !expired {
        return Ok(None);
    }
    Ok(Some(trans(PAGE_EXPIRED_KEY, &[]).await?))
}
