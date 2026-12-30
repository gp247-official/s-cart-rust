//! Pages every signed-in administrator may open: `default`, where the admin home sends an administrator without
//! the dashboard permission (S-Cart PHP `admin.default`), and `deny`, the refusal page.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-001
// @aidlc-adr ADR-rbac-admin-route-fence

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};

use crate::admin_shell::infrastructure::models::AdminUser;

/// Landing page of an administrator who may not see the dashboard.
///
/// AI-DLC: unit rbac · story US-RBAC-001
pub async fn show_default(Authenticated(_user): Authenticated<AdminUser>) -> Page {
    inertia::render("core::Default", props! {})
}

/// The refusal page, for links and plugins that send an administrator here (S-Cart PHP `admin.deny`).
///
/// AI-DLC: unit rbac · story US-RBAC-001
pub async fn show_deny(Authenticated(_user): Authenticated<AdminUser>) -> Page {
    inertia::render(
        "core::Deny",
        props! { "path" => Option::<String>::None, "method" => Option::<String>::None },
    )
}
