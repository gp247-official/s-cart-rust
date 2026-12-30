//! When a background process counts as stopped, from the age of its last heartbeat.
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-docker-compose-stack
// @aidlc-adr ADR-installer-deploy-process-heartbeat-health

use crate::system_cli::domain::health::{HealthLevel, HealthReport};

/// A background process a site cannot do without.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-docker-compose-stack
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Process {
    /// `queue:work`.
    Worker,
    /// `schedule:work`.
    Scheduler,
}

impl Process {
    /// Cache key of the process's last heartbeat.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Worker => "gp247:heartbeat:worker",
            Self::Scheduler => "gp247:heartbeat:scheduler",
        }
    }

    /// Oldest heartbeat, in seconds, of a running process. The worker gets longer: its heartbeat waits behind other
    /// jobs, the longest of which may run two minutes.
    pub const fn max_age_secs(self) -> i64 {
        match self {
            Self::Worker => 300,
            Self::Scheduler => 180,
        }
    }

    /// Command that runs the process.
    pub const fn command(self) -> &'static str {
        match self {
            Self::Worker => "queue:work",
            Self::Scheduler => "schedule:work",
        }
    }

    /// Whether a heartbeat `age_secs` old (`None`: never seen) means the process runs.
    pub const fn is_alive(self, age_secs: Option<i64>) -> bool {
        matches!(age_secs, Some(age) if age <= self.max_age_secs())
    }

    /// Doctor line for a heartbeat `age_secs` old.
    pub fn assess(self, age_secs: Option<i64>) -> HealthReport {
        let command = self.command();
        match age_secs {
            Some(age) if self.is_alive(age_secs) => HealthReport::new(
                HealthLevel::Ok,
                format!("`{command}` answered {} second(s) ago", age.max(0)),
            ),
            Some(age) => HealthReport::new(
                HealthLevel::Warning,
                format!(
                    "`{command}` last answered {} minute(s) ago: it is stopped or overloaded; start it and read its log",
                    age / 60
                ),
            ),
            None => HealthReport::new(
                HealthLevel::Warning,
                format!("`{command}` was never seen running; start it, background work waits for it"),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recent_heartbeat_is_fine_and_an_old_one_warns() {
        for process in [Process::Worker, Process::Scheduler] {
            let limit = process.max_age_secs();
            assert_eq!(process.assess(Some(0)).level, HealthLevel::Ok);
            assert_eq!(process.assess(Some(limit)).level, HealthLevel::Ok);
            assert_eq!(process.assess(Some(limit + 1)).level, HealthLevel::Warning);
            assert!(process.assess(Some(limit + 1)).detail.contains(process.command()));
        }
    }

    #[test]
    fn a_process_never_seen_warns() {
        assert!(!Process::Worker.is_alive(None));
        let report = Process::Scheduler.assess(None);
        assert_eq!(report.level, HealthLevel::Warning);
        assert!(report.detail.contains("never seen"));
    }

    #[test]
    fn a_clock_slightly_ahead_still_counts_as_alive() {
        assert!(Process::Worker.is_alive(Some(-5)));
        assert!(Process::Worker.assess(Some(-5)).detail.contains("0 second"));
    }
}
