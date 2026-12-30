//! Limits of a sandbox process on Linux; the process sets them on itself before its first job.
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::fs;

use rustix::process::{DumpableBehavior, Resource, Rlimit, getrlimit, set_dumpable_behavior, setrlimit};
use rustix::time::{ClockId, clock_gettime};

use crate::plugin_manager::domain::sandbox::STACK_BYTES;

/// Whether memory is limited on this system.
pub const MEMORY_IS_LIMITED: bool = true;
/// Bytes of a megabyte.
const MB: u64 = 1024 * 1024;

/// Limits the server holds around the process: none here, the process limits itself.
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

/// Limits the memory of this process to `memory_mb` (its own part and the views' together, the stack aside), offers
/// it first when the whole machine runs out of memory, and keeps its memory out of crash reports.
///
/// # Errors
///
/// When a limit cannot be set, or would not hold because the allocator already reserved more.
pub fn apply_to_this_process(memory_mb: u64) -> Result<(), String> {
    let limit = memory_mb * MB + STACK_BYTES as u64;
    let held = held_bytes()?;
    if held > memory_mb * MB / 2 {
        return Err(format!(
            "the process already holds {} MB, so a limit of {memory_mb} MB would not work",
            held / MB
        ));
    }
    set(Resource::Data, limit)?;
    // WHY not an error: without it the limits above still hold.
    let _ = fs::write("/proc/self/oom_score_adj", "1000");
    // WHY: a crash report would hold visitor data, and a report sent to a program is written whatever the size limit
    // of crash files says, which keeps the dead process around for seconds.
    set_dumpable_behavior(DumpableBehavior::NotDumpable).map_err(|error| format!("crash reports stay on: {error}"))?;
    set(Resource::Core, 0)
}

/// Bytes of private memory this process holds or reserved (`data` of `/proc/self/statm`, in pages).
fn held_bytes() -> Result<u64, String> {
    let sizes = fs::read_to_string("/proc/self/statm").map_err(|error| format!("memory use is unknown: {error}"))?;
    let pages = sizes
        .split_whitespace()
        .nth(5)
        .and_then(|field| field.parse::<u64>().ok());
    pages
        .map(|pages| pages.saturating_mul(rustix::param::page_size() as u64))
        .ok_or_else(|| "memory use is unknown".to_string())
}

/// Lets the current job use the processor for `seconds` more; the system ends the process after that.
///
/// # Errors
///
/// When the limit cannot be set.
pub fn allow_processor_time(seconds: u64) -> Result<(), String> {
    let used = clock_gettime(ClockId::ProcessCPUTime).tv_sec;
    let limit = u64::try_from(used)
        .unwrap_or(0)
        .saturating_add(seconds)
        .saturating_add(1);
    let maximum = getrlimit(Resource::Cpu).maximum;
    let current = Some(maximum.map_or(limit, |maximum| limit.min(maximum)));
    setrlimit(Resource::Cpu, Rlimit { current, maximum })
        .map_err(|error| format!("no limit of processor time: {error}"))
}

/// Sets both the current and the largest value of `resource`, so it cannot be raised again.
fn set(resource: Resource, value: u64) -> Result<(), String> {
    let limit = Rlimit {
        current: Some(value),
        maximum: Some(value),
    };
    setrlimit(resource, limit).map_err(|error| format!("limit {resource:?} was refused: {error}"))
}
