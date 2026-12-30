//! Sandbox processes: starting one and talking to it (`child`), its side of the conversation (`worker`) and the
//! limits the operating system enforces on it (`limits`).
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

pub mod child;
#[cfg_attr(target_os = "linux", path = "limits_linux.rs")]
#[cfg_attr(windows, path = "limits_windows.rs")]
#[cfg_attr(not(any(target_os = "linux", windows)), path = "limits_other.rs")]
pub mod limits;
pub mod worker;
