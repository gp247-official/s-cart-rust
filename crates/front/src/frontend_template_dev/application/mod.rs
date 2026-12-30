//! Template services: sandboxed engine, extension registries, routes, resolution, rendering, validation and
//! installation of packages.
// @aidlc-unit frontend-template-dev

pub mod asset_marks;
pub mod bundled_template;
pub mod extensions;
pub mod hook_data;
pub mod installer;
pub mod layout_blocks;
pub mod plugin_context;
pub mod render;
pub mod render_pool;
pub mod resolver;
pub mod routes;
pub mod sandbox_filters;
pub mod sandbox_host;
pub mod sandbox_tasks;
pub mod screen_job;
pub mod theme_engine;
pub mod theme_host;
pub mod theme_options;
pub mod validator;
