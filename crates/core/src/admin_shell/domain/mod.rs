//! Domain layer of `admin-shell`: plain types and rules, no framework I/O
//! (ADR-compat-foundation-framework-first, decision 6).
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-plugin-ui-slots

pub mod admin_account;
pub mod admin_locale;
pub mod admin_path;
pub mod config_form;
pub mod custom_field;
pub mod list_query;
pub mod login_failure;
pub mod login_throttle;
pub mod media_library;
pub mod media_path;
pub mod menu;
pub mod notice;
pub mod operation_log;
pub mod password_policy;
pub mod readiness;
pub mod registry;
pub mod route_rule;
pub mod server_info;
pub mod store_info;
pub mod system_alert;
pub mod text;
