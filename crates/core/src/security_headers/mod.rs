//! Unit `security-headers`: security headers on every response of the application with conservative defaults, HSTS
//! opt-in, one switch per header on an administrator screen, an emergency switch in the environment, doctor checks
//! and a probe of the headers visitors really receive (logical design `security-headers_logical_design.md`).
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-defaults
// @aidlc-adr ADR-security-headers-global-policy-middleware

pub mod application;
pub mod domain;
pub mod infrastructure;

pub use application::grants::{FeatureGrant, SecurityHeaderGrants, security_header_grants};
pub use domain::hsts::{HstsSetting, InvalidSecuritySetting, MaxAgeStep};
pub use domain::policy::{BrowserFeature, HeaderPolicy, ResponseKind, SecurityHeader};
pub use infrastructure::middleware::security_headers;
