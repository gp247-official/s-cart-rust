//! Where an extension stands (no trace, only on disk, awaiting approval, installed, orphan), which operations that
//! allows, and the version rules of an update, a rollback and the clean-up of old versions. Every refusal here
//! happens before any side effect (PHP `orphan-*`, `extension-update-flow`, `manifest-min-update-from`).
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-active-requires-source
// @aidlc-story US-PLG-orphan-source-missing-notice
// @aidlc-story US-PLG-remove-not-installed
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer

use serde::Serialize;

use super::errors::ProblemCode;
use super::version::Version;

/// Presence of an extension.
///
/// AI-DLC: unit plugin-manager · story US-PLG-active-requires-source
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    /// No record, nothing on disk.
    Absent,
    /// Version directories on disk, no record (copied by hand; never served).
    LocalOnly,
    /// A record with a checked version awaiting approval, nothing active yet.
    PendingApproval,
    /// A record whose active version directory exists.
    Installed,
    /// A record whose active (or pending) version directory is missing.
    Orphan,
}

/// What the record says, for the presence rule.
///
/// AI-DLC: unit plugin-manager · story US-PLG-active-requires-source
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordView {
    /// Version being served.
    pub active: Option<Version>,
    /// Checked version awaiting approval.
    pub pending: Option<Version>,
}

/// Presence from the record (if any) and the versions found on disk.
///
/// AI-DLC: unit plugin-manager · story US-PLG-active-requires-source
pub fn presence(record: Option<&RecordView>, on_disk: &[Version]) -> Presence {
    let present = |version: &Version| on_disk.contains(version);
    match record {
        None if on_disk.is_empty() => Presence::Absent,
        None => Presence::LocalOnly,
        Some(RecordView {
            active: Some(active), ..
        }) => {
            if present(active) {
                Presence::Installed
            } else {
                Presence::Orphan
            }
        }
        Some(RecordView {
            pending: Some(pending), ..
        }) if present(pending) => Presence::PendingApproval,
        Some(_) => Presence::Orphan,
    }
}

/// Operations of the lifecycle service.
///
/// AI-DLC: unit plugin-manager · story US-PLG-003
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Stage a new version from a package (upload, CLI, local directory).
    Install,
    /// Approve the pending version's permissions and activate it.
    Approve,
    /// Turn the extension on (globally or for a store).
    Enable,
    /// Turn the extension off.
    Disable,
    /// Serve the previous version again.
    Rollback,
    /// Remove the extension (keeps its configuration).
    Uninstall,
    /// Drop the record of an orphan.
    Forget,
    /// Delete directories that were never installed.
    Purge,
}

impl Action {
    /// The log spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Approve => "approve",
            Self::Enable => "enable",
            Self::Disable => "disable",
            Self::Rollback => "rollback",
            Self::Uninstall => "uninstall",
            Self::Forget => "forget",
            Self::Purge => "purge",
        }
    }
}

/// Whether `action` applies to an extension in `presence`; `has_pending` says whether a version awaits approval.
///
/// # Errors
///
/// The refusal code: `orphan_source_missing`, `not_installed_use_purge`, `not_orphan_use_uninstall`, `not_found`
/// or `action_not_allowed`.
///
/// AI-DLC: unit plugin-manager · story US-PLG-orphan-source-missing-notice
pub fn allowed(presence: Presence, action: Action, has_pending: bool) -> Result<(), ProblemCode> {
    match (presence, action) {
        (Presence::Orphan, Action::Forget) | (Presence::LocalOnly, Action::Purge) => Ok(()),
        (Presence::Installed | Presence::PendingApproval, Action::Forget) => Err(ProblemCode::NotOrphanUseUninstall),
        (Presence::LocalOnly | Presence::Absent, Action::Forget) => Err(ProblemCode::NotFound),
        (Presence::Orphan, _) => Err(ProblemCode::OrphanSourceMissing),
        (_, Action::Install) => Ok(()),
        (Presence::PendingApproval, Action::Approve | Action::Uninstall) => Ok(()),
        (Presence::Installed, Action::Approve) if has_pending => Ok(()),
        (Presence::Installed, Action::Enable | Action::Disable | Action::Rollback | Action::Uninstall) => Ok(()),
        (Presence::LocalOnly, Action::Uninstall) => Err(ProblemCode::NotInstalledUsePurge),
        (Presence::Absent, _) => Err(ProblemCode::NotFound),
        _ => Err(ProblemCode::ActionNotAllowed),
    }
}

/// Checks a new version against what is installed: never the same version twice, never lower than the active
/// one, and `minUpdateFrom` of the new version at most the active one.
///
/// # Errors
///
/// `already_installed`, `downgrade_refused` or `update_from_too_old`.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub fn check_new_version(
    new: &Version,
    active: Option<&Version>,
    on_disk: &[Version],
    min_update_from: Option<&Version>,
) -> Result<(), ProblemCode> {
    if on_disk.contains(new) {
        return Err(ProblemCode::AlreadyInstalled);
    }
    let Some(active) = active else {
        return Ok(());
    };
    if new < active {
        return Err(ProblemCode::DowngradeRefused);
    }
    if min_update_from.is_some_and(|floor| floor > active) {
        return Err(ProblemCode::UpdateFromTooOld);
    }
    Ok(())
}

/// The version a rollback serves: the highest version on disk below `active`.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub fn previous_version(on_disk: &[Version], active: &Version) -> Option<Version> {
    on_disk.iter().filter(|v| *v < active).max().cloned()
}

/// Versions to delete after the pointer moved: everything but `active`, `pending` and the `keep - 1` highest
/// versions below `active`.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub fn versions_to_prune(
    on_disk: &[Version],
    active: &Version,
    pending: Option<&Version>,
    keep: usize,
) -> Vec<Version> {
    let mut older: Vec<&Version> = on_disk.iter().filter(|v| *v < active).collect();
    older.sort();
    older.reverse();
    let kept_older = keep.saturating_sub(1);
    let mut prune: Vec<Version> = older.into_iter().skip(kept_older).cloned().collect();
    prune.retain(|v| Some(v) != pending);
    prune.sort();
    prune
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn record(active: Option<&str>, pending: Option<&str>) -> RecordView {
        RecordView {
            active: active.map(v),
            pending: pending.map(v),
        }
    }

    #[test]
    fn presence_follows_the_record_and_the_disk() {
        assert_eq!(presence(None, &[]), Presence::Absent);
        assert_eq!(presence(None, &[v("1.0")]), Presence::LocalOnly);
        assert_eq!(
            presence(Some(&record(Some("1.0"), None)), &[v("1.0.0")]),
            Presence::Installed
        );
        assert_eq!(
            presence(Some(&record(Some("1.0"), Some("1.1"))), &[v("1.0")]),
            Presence::Installed
        );
        assert_eq!(
            presence(Some(&record(Some("1.0"), None)), &[v("2.0")]),
            Presence::Orphan
        );
        assert_eq!(
            presence(Some(&record(None, Some("1.1"))), &[v("1.1")]),
            Presence::PendingApproval
        );
        assert_eq!(presence(Some(&record(None, Some("1.1"))), &[]), Presence::Orphan);
        assert_eq!(presence(Some(&record(None, None)), &[v("1.0")]), Presence::Orphan);
    }

    #[test]
    fn orphans_refuse_everything_but_forget() {
        for action in [
            Action::Install,
            Action::Approve,
            Action::Enable,
            Action::Rollback,
            Action::Uninstall,
        ] {
            assert_eq!(
                allowed(Presence::Orphan, action, true),
                Err(ProblemCode::OrphanSourceMissing)
            );
        }
        assert_eq!(allowed(Presence::Orphan, Action::Forget, false), Ok(()));
    }

    #[test]
    fn only_an_orphan_is_forgotten() {
        for presence in [Presence::Installed, Presence::PendingApproval] {
            assert_eq!(
                allowed(presence, Action::Forget, false),
                Err(ProblemCode::NotOrphanUseUninstall)
            );
        }
        for presence in [Presence::LocalOnly, Presence::Absent] {
            assert_eq!(allowed(presence, Action::Forget, false), Err(ProblemCode::NotFound));
        }
    }

    #[test]
    fn operations_follow_the_presence_table() {
        assert_eq!(
            allowed(Presence::LocalOnly, Action::Uninstall, false),
            Err(ProblemCode::NotInstalledUsePurge)
        );
        assert_eq!(allowed(Presence::LocalOnly, Action::Purge, false), Ok(()));
        assert_eq!(allowed(Presence::LocalOnly, Action::Install, false), Ok(()));
        assert_eq!(
            allowed(Presence::Absent, Action::Enable, false),
            Err(ProblemCode::NotFound)
        );
        assert_eq!(allowed(Presence::Absent, Action::Install, false), Ok(()));
        assert_eq!(allowed(Presence::PendingApproval, Action::Approve, true), Ok(()));
        assert_eq!(
            allowed(Presence::PendingApproval, Action::Enable, true),
            Err(ProblemCode::ActionNotAllowed)
        );
        assert_eq!(
            allowed(Presence::Installed, Action::Approve, false),
            Err(ProblemCode::ActionNotAllowed)
        );
        assert_eq!(allowed(Presence::Installed, Action::Approve, true), Ok(()));
        assert_eq!(
            allowed(Presence::Installed, Action::Purge, false),
            Err(ProblemCode::ActionNotAllowed)
        );
        for action in [Action::Enable, Action::Disable, Action::Rollback, Action::Uninstall] {
            assert_eq!(allowed(Presence::Installed, action, false), Ok(()));
        }
        assert_eq!(Action::Rollback.as_str(), "rollback");
    }

    #[test]
    fn new_versions_must_move_forward_from_an_allowed_floor() {
        let disk = [v("1.0"), v("1.2")];
        assert_eq!(
            check_new_version(&v("1.2.0"), Some(&v("1.2")), &disk, None),
            Err(ProblemCode::AlreadyInstalled)
        );
        assert_eq!(
            check_new_version(&v("1.1"), Some(&v("1.2")), &disk, None),
            Err(ProblemCode::DowngradeRefused)
        );
        assert_eq!(
            check_new_version(&v("2.0"), Some(&v("1.2")), &disk, Some(&v("1.5"))),
            Err(ProblemCode::UpdateFromTooOld)
        );
        assert_eq!(
            check_new_version(&v("2.0"), Some(&v("1.2")), &disk, Some(&v("1.2.0"))),
            Ok(())
        );
        assert_eq!(check_new_version(&v("0.5"), None, &[], Some(&v("9.0"))), Ok(()));
    }

    #[test]
    fn rollback_and_retention_keep_the_previous_version() {
        let disk = [v("1.0"), v("1.1"), v("1.2"), v("2.0"), v("3.0")];
        assert_eq!(previous_version(&disk, &v("2.0")), Some(v("1.2")));
        assert_eq!(previous_version(&disk, &v("1.0")), None);
        assert_eq!(
            versions_to_prune(&disk, &v("2.0"), Some(&v("3.0")), 2),
            [v("1.0"), v("1.1")]
        );
        assert_eq!(versions_to_prune(&disk, &v("2.0"), Some(&v("1.1")), 2), [v("1.0")]);
        assert_eq!(versions_to_prune(&disk, &v("1.0"), None, 2), Vec::<Version>::new());
        assert_eq!(
            versions_to_prune(&disk, &v("2.0"), None, 1),
            [v("1.0"), v("1.1"), v("1.2")]
        );
    }
}
