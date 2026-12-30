//! Infrastructure layer of `admin-shell`: models, middleware, handlers and the provider wiring.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-inertia-react-shell

pub mod alert_refresh;
pub mod commands;
pub mod handlers;
pub mod log_retention;
pub mod media_headers;
pub mod media_jobs;
pub mod middleware;
pub mod models;
pub mod notice_listeners;
pub mod notice_retention;
pub mod own_password_limit;
pub mod page_expired;
pub mod provider;
pub mod proxy_observation;
pub mod record_operation;
pub mod routes;
pub mod shared_props;
pub mod upload_origin;
