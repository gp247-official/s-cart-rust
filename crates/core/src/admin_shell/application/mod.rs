//! Application layer of `admin-shell`: services that call the framework directly
//! (ADR-compat-foundation-framework-first).
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-plugin-ui-slots

pub mod admin_locale;
pub mod admin_sign_in;
pub mod alert_checks;
pub mod authentication;
pub mod cache_actions;
pub mod config_form;
pub mod core_config;
pub mod custom_config;
pub mod custom_fields;
pub mod dashboard_data;
pub mod disk_space;
pub mod i18n;
pub mod list_search;
pub mod login_failures;
pub mod mail_check;
pub mod media_document;
pub mod media_image;
pub mod media_library;
pub mod notice_hub;
pub mod notices;
pub mod operation_log;
pub mod password_policy;
pub mod picture_metadata;
pub mod readiness;
pub mod registry;
pub mod store_info;
pub mod store_info_fields;
pub mod store_scoped;
pub mod system_alerts;
pub mod translator;
