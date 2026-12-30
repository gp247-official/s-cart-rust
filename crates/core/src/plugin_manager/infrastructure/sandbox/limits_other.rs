//! Systems without a memory limit for sandbox processes: only the time limit of the server applies, so installed
//! packages run there with `APP_DEBUG` alone.
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

/// Whether memory is limited on this system.
pub const MEMORY_IS_LIMITED: bool = false;

/// Limits the server holds around the process: none.
#[derive(Debug)]
pub struct Outer;

impl Outer {
    /// Nothing to do.
    ///
    /// # Errors
    ///
    /// Never.
    pub fn around(_process: &tokio::process::Child, _memory_mb: u64) -> Result<Self, String> {
        Ok(Self)
    }
}

/// Nothing to do.
///
/// # Errors
///
/// Never.
pub fn apply_to_this_process(_memory_mb: u64) -> Result<(), String> {
    Ok(())
}

/// Nothing to do.
///
/// # Errors
///
/// Never.
pub fn allow_processor_time(_seconds: u64) -> Result<(), String> {
    Ok(())
}
