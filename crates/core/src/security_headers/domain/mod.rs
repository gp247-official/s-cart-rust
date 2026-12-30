//! Pure rules of the security headers: HSTS steps, the header policy per kind of response, and the comparison of the
//! headers a visitor receives with the policy. No I/O.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-defaults

pub mod hsts;
pub mod policy;
pub mod probe;
