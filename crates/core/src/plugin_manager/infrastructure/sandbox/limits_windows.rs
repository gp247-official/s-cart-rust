//! Limits of a sandbox process on Windows (development and tests): the server puts the process in a job object that
//! caps its memory and ends it together with the server.
//!
//! The only file of the crate with `unsafe`: the safe wrappers of job objects offer no memory limit.
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::io;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};

/// Whether memory is limited on this system.
pub const MEMORY_IS_LIMITED: bool = true;
/// Bytes of a megabyte.
const MB: u64 = 1024 * 1024;

/// The job object around the process. Closing it ends the process.
#[derive(Debug)]
pub struct Outer(HANDLE);

// SAFETY: a job object handle may be used and closed from any thread; this type only closes it, once, on drop.
unsafe impl Send for Outer {}
// SAFETY: as above; a shared reference offers no operation at all.
unsafe impl Sync for Outer {}

impl Drop for Outer {
    fn drop(&mut self) {
        // SAFETY: the handle came from `CreateJobObjectW`, is not null and is closed only here.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

impl Outer {
    /// Puts `process` in a new job object with `memory_mb` of memory.
    ///
    /// # Errors
    ///
    /// The refusal of the system.
    pub fn around(process: &tokio::process::Child, memory_mb: u64) -> Result<Self, String> {
        let refused = |what: &str| format!("{what}: {}", io::Error::last_os_error());
        let handle = process.raw_handle().ok_or("the process already ended")?;
        // SAFETY: both pointers may be null, which asks for default security and no name.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(refused("no job object"));
        }
        let job = Self(job);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        limits.ProcessMemoryLimit = usize::try_from(memory_mb * MB).unwrap_or(usize::MAX);
        let size = u32::try_from(size_of_val(&limits)).map_err(|error| error.to_string())?;
        // SAFETY: `limits` is the structure this information class expects, alive during the call, and `size` is its
        // size; the job handle is open.
        let set = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size,
            )
        };
        if set == 0 {
            return Err(refused("no memory limit"));
        }
        // SAFETY: both handles are open: `process` is borrowed and not yet waited for, the job is owned above.
        if unsafe { AssignProcessToJobObject(job.0, handle.cast()) } == 0 {
            return Err(refused("the process was not limited"));
        }
        Ok(job)
    }
}

/// Nothing to do: the server limits the process from outside, before its first job.
///
/// # Errors
///
/// Never.
pub fn apply_to_this_process(_memory_mb: u64) -> Result<(), String> {
    Ok(())
}

/// Nothing to do: the process ends with the server, and the server ends it when a job takes too long.
///
/// # Errors
///
/// Never.
pub fn allow_processor_time(_seconds: u64) -> Result<(), String> {
    Ok(())
}
