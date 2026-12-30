//! Application layer of `system-cli`: services built on the framework's console, database and config.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-001

pub mod admin_password;
pub mod confirmation;
pub mod core_checks;
pub mod doctor;
pub mod envelope;
pub mod health_checks;
pub mod info;
pub mod mail_check;
pub mod password_input;
pub mod precondition;
pub mod report;
