//! `gp247:doctor` checks: the fixed environment group, then every registered check.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-004
// @aidlc-story US-CLI-doctor-registered-checks
// @aidlc-adr ADR-system-cli-health-check-registry

use std::path::Path;

use super::health_checks::HealthChecks;
use super::info::gp247_packages;
use super::precondition::{InstallProbe, InstallState, Precondition};
use crate::system_cli::domain::health::{DoctorReport, DoctorRow, DoctorStatus};

/// Runs every check: environment lines (`binary`, `storage_writable`, `database`, `installed`), then each
/// registered check whose precondition holds and whose name is not printed yet. Only writes a temporary
/// file in `storage/`, removed at once.
///
/// AI-DLC: unit system-cli · story US-CLI-004
pub async fn run_doctor(checks: &HealthChecks) -> DoctorReport {
    let mut report = DoctorReport::default();
    report.push(binary_row().await);
    report.push(storage_row(&laravel::config().app.storage_path("")));
    let database = InstallProbe::database().await;
    report.push(match &database {
        Ok(()) => DoctorRow::new("database", DoctorStatus::Pass, "connected"),
        Err(reason) => DoctorRow::new("database", DoctorStatus::Fail, format!("unreachable: {reason}")),
    });
    let installed = if database.is_ok() {
        let (row, installed) = installed_row().await;
        report.push(row);
        installed
    } else {
        report.push(DoctorRow::skipped("installed", "database unreachable"));
        false
    };
    for check in checks.iter() {
        if report.has(check.name()) {
            continue;
        }
        let row = match (check.needs(), database.is_ok(), installed) {
            (Precondition::Database | Precondition::Installed, false, _) => {
                DoctorRow::skipped(check.name(), "database unreachable")
            }
            (Precondition::Installed, true, false) => DoctorRow::skipped(check.name(), "not installed"),
            _ => match check.run().await {
                Ok(result) => DoctorRow::from_report(check.name(), result),
                Err(error) => {
                    tracing::error!(check = check.name(), error = %format!("{error:#}"), "health check failed");
                    DoctorRow::skipped(check.name(), "check failed")
                }
            },
        };
        report.push(row);
    }
    report
}

/// `binary`: the application and the GP247 crates compiled into it.
async fn binary_row() -> DoctorRow {
    let app = laravel::config().app.name.clone();
    let packages = gp247_packages()
        .await
        .iter()
        .map(|package| format!("{} {}", package.name, package.version))
        .collect::<Vec<_>>()
        .join(", ");
    DoctorRow::new("binary", DoctorStatus::Pass, format!("{app}: {packages}"))
}

/// `storage_writable`: writes and removes a probe file in `storage`.
///
/// AI-DLC: unit system-cli · story US-CLI-004
pub fn storage_row(storage: &Path) -> DoctorRow {
    let probe = storage.join(format!(".gp247-doctor-{}", laravel::str::random(12)));
    // WHY: the directory is never created here; a missing `storage` is a deployment fault the doctor reports.
    // WHY: `create_new` never follows or truncates an existing file of that name.
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .and_then(|mut file| std::io::Write::write_all(&mut file, b"gp247"))
        .and_then(|()| std::fs::remove_file(&probe));
    match written {
        Ok(()) => DoctorRow::new("storage_writable", DoctorStatus::Pass, "storage is writable"),
        Err(error) => {
            tracing::warn!(%error, "storage is not writable");
            DoctorRow::new(
                "storage_writable",
                DoctorStatus::Fail,
                format!("cannot write in {} ({})", storage.display(), error.kind()),
            )
        }
    }
}

/// `installed`: how far the installation got and the migrations still to run; also whether checks that read the core
/// tables may run.
async fn installed_row() -> (DoctorRow, bool) {
    match InstallProbe::state().await {
        Ok(InstallState::Installed) => (pending_row().await, true),
        Ok(InstallState::Prepared) => (
            DoctorRow::new(
                "installed",
                DoctorStatus::Warn,
                "the tables exist but the site has no data yet; run `gp247:install`",
            ),
            true,
        ),
        Ok(InstallState::Empty) => (
            DoctorRow::new("installed", DoctorStatus::Warn, "not installed; run `gp247:install`"),
            false,
        ),
        Err(error) => {
            tracing::error!(error = %format!("{error:#}"), "could not read the schema");
            (DoctorRow::skipped("installed", "check failed"), false)
        }
    }
}

/// `installed` line of an installed site: warns about migrations still to run.
async fn pending_row() -> DoctorRow {
    match InstallProbe::pending_migrations().await {
        Ok(0) => DoctorRow::new("installed", DoctorStatus::Pass, "installed, no pending migration"),
        Ok(pending) => DoctorRow::new(
            "installed",
            DoctorStatus::Warn,
            format!("installed, {pending} pending migration(s); run `gp247:update`"),
        ),
        Err(error) => {
            tracing::warn!(error = %format!("{error:#}"), "could not count pending migrations");
            DoctorRow::new("installed", DoctorStatus::Pass, "installed")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_writable_directory_passes_and_keeps_nothing() {
        let dir = std::env::temp_dir().join(format!("gp247-doctor-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let row = storage_row(&dir);
        assert_eq!(row.status, DoctorStatus::Pass);
        assert_eq!(std::fs::read_dir(&dir).map(Iterator::count).unwrap_or(1), 0);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn an_unwritable_path_fails() {
        let file = std::env::temp_dir().join(format!("gp247-doctor-file-{}", std::process::id()));
        std::fs::write(&file, b"x").expect("temp file");
        let row = storage_row(&file.join("sub"));
        assert_eq!(row.status, DoctorStatus::Fail);
        let _ = std::fs::remove_file(&file);
    }
}
