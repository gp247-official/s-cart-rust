//! Room left on the disk that keeps the pictures. The database is often on the same one: when it is full, no order can be
//! saved, so uploads stop before that.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-media-manager

use crate::admin_shell::domain::media_path::MEDIA_ROOT;
use crate::system_cli::domain::health::{HealthLevel, HealthReport};
use crate::system_cli::{CheckFuture, HealthCheck, Precondition};

const MB: u64 = 1024 * 1024;
/// Below it nothing more is uploaded.
const NEEDED: u64 = 512 * MB;
/// Below it the owner is warned.
const LOW: u64 = 2048 * MB;

/// Bytes free where the pictures are kept; `None` when the system does not say.
fn free() -> Option<u64> {
    let folder = laravel::config().app.base_path.join(format!("public{MEDIA_ROOT}"));
    // WHY its parents: the folder is only made with the first picture.
    folder.ancestors().find_map(free_at)
}

#[cfg(target_os = "linux")]
fn free_at(path: &std::path::Path) -> Option<u64> {
    let disk = rustix::fs::statvfs(path).ok()?;
    Some(disk.f_bavail.saturating_mul(disk.f_frsize))
}

/// Sites run on Linux; elsewhere (a developer's machine) nothing is limited.
#[cfg(not(target_os = "linux"))]
fn free_at(_path: &std::path::Path) -> Option<u64> {
    None
}

/// Whether there is room for another upload.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub fn has_room() -> bool {
    free().is_none_or(|free| free >= NEEDED)
}

/// What the doctor says about `free` bytes.
fn assess(free: Option<u64>) -> HealthReport {
    let Some(free) = free else {
        return HealthReport::new(
            HealthLevel::Info,
            "this system does not tell how much disk space is left",
        );
    };
    let left = free / MB;
    if free < NEEDED {
        HealthReport::new(
            HealthLevel::Critical,
            format!(
                "{left} MB of disk space is left: uploads are refused, and orders fail once it is full; make room now"
            ),
        )
    } else if free < LOW {
        HealthReport::new(
            HealthLevel::Warning,
            format!("{left} MB of disk space is left; make room soon"),
        )
    } else {
        HealthReport::new(HealthLevel::Ok, format!("{left} MB of disk space is left"))
    }
}

/// `disk_space`: whether the disk of the site is about to fill up.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub struct DiskSpaceCheck;

impl HealthCheck for DiskSpaceCheck {
    fn name(&self) -> &'static str {
        "disk_space"
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(assess(laravel::task::spawn_blocking(free).await?)) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owner_hears_of_a_disk_filling_up_before_uploads_stop() {
        for (free, level) in [
            (None, HealthLevel::Info),
            (Some(100 * MB), HealthLevel::Critical),
            (Some(NEEDED), HealthLevel::Warning),
            (Some(LOW), HealthLevel::Ok),
        ] {
            assert_eq!(assess(free).level, level, "{free:?}");
        }
    }
}
