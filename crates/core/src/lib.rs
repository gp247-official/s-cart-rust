//! GP247 core.
//!
//! Layout (ADR-compat-foundation-workspace-crate-layout, ADR-compat-foundation-framework-adapter-boundary):
//! - [`kernel`]: value types shared by every GP247 crate; no framework dependency.
//! - `<unit>::domain` / `<unit>::application`: pure business rules and ports (traits); no framework dependency.
//! - `<unit>::infrastructure`: handlers, middleware, models and adapters; the only place that uses `laravel`.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-framework-adapter-layer

pub mod admin_shell;
pub mod api_sync;
pub mod compat_foundation;
pub mod installer_deploy;
pub mod kernel;
pub mod plugin_manager;
pub mod rbac;
pub mod security_headers;
pub mod system_cli;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use compat_foundation::infrastructure::provider::{CoreConfig, CoreServiceProvider};
pub use compat_foundation::infrastructure::schema;
