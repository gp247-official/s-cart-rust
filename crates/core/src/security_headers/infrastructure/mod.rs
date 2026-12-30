//! Framework side of the security headers: the global middleware, the settings screen, the doctor checks, the install
//! step and the provider wiring.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-defaults

pub mod checks;
pub mod handlers;
pub mod install;
pub mod middleware;
pub mod provider;
