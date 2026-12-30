//! Unit `rbac`: URI-based role permissions for every admin route, the action fence and the role, permission
//! and administrator screens (logical design `rbac_logical_design.md`).
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization
// @aidlc-story US-RBAC-001

pub mod application;
pub mod domain;
pub mod infrastructure;

pub use application::fence::{ActionFence, ActionFences, FenceFuture, action_fences};
pub use infrastructure::events::AdminAccessDenied;
pub use infrastructure::route_fence::{UnfencedRoute, unfenced_admin_routes};
