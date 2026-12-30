//! Wiring of `rbac` into the core provider: path flags of its pages, the RBAC snapshot, the action fences and
//! the routes.
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization
// @aidlc-story US-RBAC-action-fence-fail-closed
// @aidlc-adr ADR-rbac-effective-permission-cache
// @aidlc-adr ADR-rbac-action-fence-seam

use laravel::config::Config;
use laravel::container::Registrar;

use super::routes::{self, DEFAULT_PATH, DENY_PATH, MANAGEMENT_PATHS};
use crate::admin_shell::application::registry::admin_slots;
use crate::admin_shell::domain::registry::MenuItem;
use crate::admin_shell::domain::route_rule::RouteRule;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::rbac::application::fence::ActionFences;
use crate::rbac::application::snapshot::RbacStore;

/// Declares the landing and refusal pages, open to every signed-in administrator; runs in the core provider's
/// `config` hook.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
pub fn configure(config: &mut Config) {
    if !config.section::<CoreConfig>().routes_enabled {
        return;
    }
    let slots = admin_slots(config);
    slots
        .route(RouteRule::new(DEFAULT_PATH).always_allow())
        .route(RouteRule::new(DENY_PATH).always_allow())
        .routes(MANAGEMENT_PATHS);
    for item in management_menu() {
        slots.menu(item);
    }
}

/// Menu entries of the Roles, Permissions and Administrators screens, grouped like S-Cart PHP.
fn management_menu() -> [MenuItem; 4] {
    [
        MenuItem::group("user_permission", "admin.menu_titles.user_permission")
            .icon("users")
            .order(800),
        MenuItem::link("user_permission.users", "admin.menu_titles.users", "user")
            .parent("user_permission")
            .icon("user")
            .order(10),
        MenuItem::link("user_permission.roles", "admin.menu_titles.roles", "role")
            .parent("user_permission")
            .icon("badge")
            .order(20),
        MenuItem::link(
            "user_permission.permissions",
            "admin.menu_titles.permission",
            "permission",
        )
        .parent("user_permission")
        .icon("key")
        .order(30),
    ]
}

/// Registers the RBAC snapshot store and the fences every crate added in its `config` hook, then the routes.
///
/// AI-DLC: unit rbac · story US-RBAC-action-fence-fail-closed
pub fn register(app: &mut Registrar) {
    let core = app.config().section::<CoreConfig>().clone();
    let fences = app.config().get::<ActionFences>().cloned().unwrap_or_default();
    app.instance(fences);
    app.instance(RbacStore::new(core.config_check_interval_ms));
    routes::mount(app, core.routes_enabled);
}
