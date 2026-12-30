//! Unit `admin-shell` (core part): the React admin shell, its plugin UI slots, admin authentication and
//! the shared list / form / configuration screens (logical design `admin-shell_logical_design.md`).
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-inertia-react-shell
// @aidlc-story US-admin-shell-plugin-ui-slots

pub mod application;
pub mod domain;
pub mod infrastructure;

pub use application::registry::{AdminRegistry, admin_slots};
pub use infrastructure::middleware::AdminStore;
pub use infrastructure::models::AdminUser;
pub use infrastructure::provider::admin_auth;
pub use infrastructure::routes::mount_admin;
pub use infrastructure::shared_props::{is_admin_path, share_admin};
