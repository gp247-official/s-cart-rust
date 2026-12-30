//! Admin routes and path patterns of `rbac`.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-001
// @aidlc-adr ADR-rbac-admin-route-fence

use laravel::container::Registrar;
use laravel::routing::Router;

use super::handlers::{admin_users, landing, permissions, roles};
use crate::admin_shell::infrastructure::routes::{mount_admin, own_password_throttle};

/// Landing page of an administrator without the dashboard permission.
pub const DEFAULT_PATH: &str = "default";
/// Refusal page.
pub const DENY_PATH: &str = "deny";
/// Admin path patterns of the Roles, Permissions and Administrators screens.
pub const MANAGEMENT_PATHS: [&str; 6] = ["role", "role/*", "permission", "permission/*", "user", "user/*"];

/// Mounts the routes of `rbac` under the admin prefix, or nothing when `enabled` is false.
///
/// AI-DLC: unit rbac · story US-RBAC-001
pub fn mount(app: &mut Registrar, enabled: bool) {
    mount_admin(app, enabled, |_| {}, admin_routes);
}

/// Screens of a signed-in administrator.
fn admin_routes(route: &mut Router) {
    route.get("/default", landing::show_default);
    route.get("/deny", landing::show_deny);
    route.get("/role", roles::index);
    route.post("/role", roles::store).middleware(own_password_throttle());
    route.post("/role/delete", roles::destroy);
    route
        .post("/role/{id}", roles::update)
        .middleware(own_password_throttle());
    route.get("/permission", permissions::index);
    route
        .post("/permission", permissions::store)
        .middleware(own_password_throttle());
    route.post("/permission/delete", permissions::destroy);
    route
        .post("/permission/{id}", permissions::update)
        .middleware(own_password_throttle());
    route.get("/user", admin_users::index);
    route
        .post("/user", admin_users::store)
        .middleware(own_password_throttle());
    route.post("/user/delete", admin_users::destroy);
    route
        .post("/user/{id}", admin_users::update)
        .middleware(own_password_throttle());
}
