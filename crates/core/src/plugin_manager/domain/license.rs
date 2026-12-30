//! Per-plugin licenses, as S-Cart PHP keeps them (ADR PHP `per-plugin-license`): the configuration row naming a
//! license, the status the marketplace returned (`detail` JSON) and what the screens show. The marketplace decides;
//! an expired or invalid license only warns, it never disables a plugin. Pure.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-005
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-plugin-manager-marketplace-license-and-updates

use serde::{Deserialize, Serialize};

use super::tier::ExtensionGroup;

/// `group` of the license rows in `gp247_admin_config`.
pub const LICENSE_GROUP: &str = "ExtensionLicense";
/// `code` of the license rows.
pub const LICENSE_CODE: &str = "extension_license";
/// Longest end date kept, in bytes: it comes from the marketplace and is stored as it is.
const MAX_EXPIRE_LEN: usize = 32;
/// Longest license key accepted (the marketplace takes no longer one).
pub const MAX_LICENSE_LEN: usize = 100;

/// Key of the license row of `(group, key)`: `<Type>.<Key>` (`Plugins.AddressVN`).
pub fn license_config_key(group: ExtensionGroup, key: &str) -> String {
    format!("{}.{key}", group.as_str())
}

/// Whether `text` can be a license key (printable ASCII, no spaces, 1–100 characters).
pub fn valid_license_key(text: &str) -> bool {
    (1..=MAX_LICENSE_LEN).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic())
}

/// The last four characters of a license key, for the screens.
pub fn masked(text: &str) -> String {
    let tail: String = text
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("••••{tail}")
}

/// Why the marketplace refused a license.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LicenseReason {
    /// Nothing wrong.
    None,
    /// Unknown key or a key of another plugin.
    Invalid,
    /// The subscription ended.
    Expired,
    /// The key does not cover this major version.
    Version,
    /// No key was sent.
    Required,
}

impl LicenseReason {
    /// Reason from the marketplace's wording; unknown words are `Invalid` (fail-closed for display only).
    pub fn parse(text: &str) -> Self {
        match text {
            "" | "none" => Self::None,
            "expired" => Self::Expired,
            "version" => Self::Version,
            "required" => Self::Required,
            _ => Self::Invalid,
        }
    }

    /// The spelling kept with a license and shown by the screens.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Invalid => "invalid",
            Self::Expired => "expired",
            Self::Version => "version",
            Self::Required => "required",
        }
    }
}

/// Stored status of a license (`detail` JSON, same keys as PHP).
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenseStatus {
    /// The marketplace accepted the key.
    pub valid: bool,
    /// Why not.
    pub reason: LicenseReason,
    /// End of the subscription as the marketplace wrote it.
    pub expire: Option<String>,
    /// Whether the marketplace answered at all.
    pub checked: bool,
}

impl LicenseStatus {
    /// Status from a marketplace verdict.
    pub fn from_verdict(allowed: bool, reason: Option<&str>, expire: Option<String>) -> Self {
        let reason = if allowed {
            LicenseReason::None
        } else {
            LicenseReason::parse(reason.unwrap_or(""))
        };
        let reason = if !allowed && reason == LicenseReason::None {
            LicenseReason::Invalid
        } else {
            reason
        };
        Self {
            valid: allowed,
            reason,
            expire: expire.filter(|date| date.len() <= MAX_EXPIRE_LEN),
            checked: true,
        }
    }

    /// Status when the marketplace could not be asked.
    pub fn unchecked() -> Self {
        Self {
            valid: false,
            reason: LicenseReason::None,
            expire: None,
            checked: false,
        }
    }

    /// Status read from a stored `detail`; anything unreadable is unchecked.
    pub fn from_detail(detail: &str) -> Self {
        serde_json::from_str(detail).unwrap_or_else(|_| Self::unchecked())
    }

    /// The `detail` JSON to store.
    pub fn to_detail(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// What the screens show.
    pub fn display(&self) -> LicenseDisplay {
        match (self.checked, self.valid) {
            (false, _) => LicenseDisplay::Unchecked,
            (true, true) => LicenseDisplay::Valid,
            (true, false) => LicenseDisplay::Warning,
        }
    }
}

/// How a stored license looks on the screens.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LicenseDisplay {
    /// Accepted.
    Valid,
    /// Refused (invalid, expired, other version): a warning, the plugin keeps running.
    Warning,
    /// Not checked yet or the marketplace did not answer.
    Unchecked,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_license_row_uses_the_php_key_and_masks_the_value() {
        assert_eq!(
            license_config_key(ExtensionGroup::Plugins, "AddressVN"),
            "Plugins.AddressVN"
        );
        assert_eq!(masked("ABCD-1234-WXYZ"), "••••WXYZ");
        assert_eq!(masked("ab"), "••••ab");
        assert!(valid_license_key("GPLA-ABC-123"));
        assert!(!valid_license_key(""));
        assert!(!valid_license_key("has space"));
        assert!(!valid_license_key(&"x".repeat(101)));
    }

    #[test]
    fn verdicts_become_statuses_that_only_warn() {
        let ok = LicenseStatus::from_verdict(true, Some("expired"), Some("2027-01-01".into()));
        assert_eq!(
            (ok.valid, ok.reason, ok.display()),
            (true, LicenseReason::None, LicenseDisplay::Valid)
        );
        let expired = LicenseStatus::from_verdict(false, Some("expired"), None);
        assert_eq!(
            (expired.reason, expired.display()),
            (LicenseReason::Expired, LicenseDisplay::Warning)
        );
        assert_eq!(
            LicenseStatus::from_verdict(false, Some("version"), None).reason,
            LicenseReason::Version
        );
        assert_eq!(
            LicenseStatus::from_verdict(false, None, None).reason,
            LicenseReason::Invalid
        );
        assert_eq!(
            LicenseStatus::from_verdict(false, Some("weird"), None).reason,
            LicenseReason::Invalid
        );
        assert_eq!(LicenseStatus::unchecked().display(), LicenseDisplay::Unchecked);
    }

    #[test]
    fn the_detail_round_trips_with_the_php_keys() {
        let status = LicenseStatus::from_verdict(false, Some("expired"), Some("2026-01-01".into()));
        let detail = status.to_detail();
        assert_eq!(
            detail,
            r#"{"valid":false,"reason":"expired","expire":"2026-01-01","checked":true}"#
        );
        assert_eq!(LicenseStatus::from_detail(&detail), status);
        assert_eq!(LicenseStatus::from_detail("not json"), LicenseStatus::unchecked());
    }
}
