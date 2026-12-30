//! Data convergence state of an extension (PHP domain model `plugin-manager_installed-version`):
//! `<Key>_installed_version` is the version whose data steps last ran, compared with the version in use.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-local-update-data-converge
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer

use serde::Serialize;

use super::version::Version;

/// Convergence of the stored data with the version in use.
///
/// AI-DLC: unit plugin-manager · story US-PLG-local-update-data-converge
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConvergeState {
    /// No `<Key>_installed_version` (or unreadable).
    Unknown,
    /// The data is older than the version in use: data steps must run.
    Pending,
    /// The data matches the version in use.
    InSync,
    /// The data is newer than the version in use (after a rollback): nothing runs, the admin is told.
    Downgrade,
}

/// State of the data recorded at `installed` against the version `in_use`.
///
/// AI-DLC: unit plugin-manager · story US-PLG-local-update-data-converge
pub fn converge_state(installed: Option<&str>, in_use: &Version) -> ConvergeState {
    match installed.and_then(Version::parse) {
        None => ConvergeState::Unknown,
        Some(installed) if installed < *in_use => ConvergeState::Pending,
        Some(installed) if installed > *in_use => ConvergeState::Downgrade,
        Some(_) => ConvergeState::InSync,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_states_of_php() {
        let in_use = Version::parse("1.2").unwrap();
        assert_eq!(converge_state(None, &in_use), ConvergeState::Unknown);
        assert_eq!(converge_state(Some("garbage"), &in_use), ConvergeState::Unknown);
        assert_eq!(converge_state(Some("1.1"), &in_use), ConvergeState::Pending);
        assert_eq!(converge_state(Some("1.2.0"), &in_use), ConvergeState::InSync);
        assert_eq!(converge_state(Some("2.0"), &in_use), ConvergeState::Downgrade);
    }
}
