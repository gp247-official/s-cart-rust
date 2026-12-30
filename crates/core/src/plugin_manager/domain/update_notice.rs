//! Update notices: which installed templates, declarative plugins and bundled plugins have a newer release on the
//! marketplace, and what stands between the running version and the new one. Pure.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-license-and-updates

use serde::{Deserialize, Serialize};

use super::license::LicenseStatus;
use super::version::Version;

/// Platform name the core sends and looks for in `platforms`.
pub const PLATFORM: &str = "rust";

/// One installed extension, as sent to `check-update`.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LocalItem {
    /// `Plugins` or `Templates`.
    #[serde(rename = "type")]
    pub group: String,
    /// `configKey`.
    pub key: String,
    /// Version running.
    pub version: String,
    /// Compiled into the binary (P4): updated with a binary release, not by package.
    #[serde(skip)]
    pub bundled: bool,
    /// Stored per-plugin license, sent so the marketplace returns its verdict (PHP per-plugin-license #7).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
}

/// One newer release the marketplace reported.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RemoteItem {
    /// `Plugins` or `Templates`.
    #[serde(rename = "type", default)]
    pub group: String,
    /// `configKey`.
    #[serde(default)]
    pub key: String,
    /// Newest version.
    #[serde(default)]
    pub version: String,
    /// Platforms of that release, when the marketplace says.
    #[serde(default)]
    pub platforms: Option<Vec<String>>,
    /// Product page.
    #[serde(default)]
    pub link: Option<String>,
    /// The release needs a license.
    #[serde(default)]
    pub require_license: bool,
    /// Verdict on the license sent (`none` = accepted).
    #[serde(default)]
    pub license_reason: Option<String>,
    /// End of the subscription.
    #[serde(default)]
    pub license_expire_at: Option<String>,
    /// Lowest installed version that can be updated directly; empty means any.
    #[serde(default)]
    pub require_update_from: Option<String>,
}

/// License statuses to store from a `check-update` answer: every returned item that needs a license and whose
/// license was sent, as `(group, key, status)` (the marketplace decides; `none` means accepted).
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub fn license_verdicts(local: &[LocalItem], remote: &[RemoteItem]) -> Vec<(String, String, LicenseStatus)> {
    // WHY from the local items: one verdict each, however often the answer repeats an extension.
    local
        .iter()
        .filter(|item| item.license.is_some())
        .filter_map(|item| {
            let answer = remote
                .iter()
                .find(|r| r.require_license && r.group == item.group && r.key == item.key)?;
            let reason = answer.license_reason.as_deref().unwrap_or("none");
            let status = LicenseStatus::from_verdict(reason == "none", Some(reason), answer.license_expire_at.clone());
            Some((item.group.clone(), item.key.clone(), status))
        })
        .collect()
}

/// Whether the release is known to run on this platform.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    /// `platforms` lists `rust`.
    Rust,
    /// The marketplace did not say.
    Unconfirmed,
}

/// A newer release of an installed extension.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateNotice {
    /// Group.
    pub group: String,
    /// Key.
    pub key: String,
    /// Version running.
    pub current: String,
    /// Newer version.
    pub available: String,
    /// Platform support.
    pub support: Support,
    /// Comes with a binary release (bundled plugin).
    pub bundled: bool,
    /// Product page (`https` only).
    pub link: Option<String>,
    /// A license must be entered or renewed before the update.
    #[serde(default)]
    pub license_needed: bool,
    /// Lowest version that can be updated directly, when the running one is below it.
    #[serde(default)]
    pub blocked_below: Option<String>,
}

/// Notices for `local` from the marketplace's `remote` answer: same group and key, strictly newer, not marked for
/// other platforms only. Sorted by group then key.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub fn notices(local: &[LocalItem], remote: &[RemoteItem]) -> Vec<UpdateNotice> {
    let mut found: Vec<UpdateNotice> = remote
        .iter()
        .filter_map(|item| {
            let installed = local.iter().find(|l| l.group == item.group && l.key == item.key)?;
            let available = Version::parse(&item.version)?;
            let current = Version::parse(&installed.version)?;
            if available <= current {
                return None;
            }
            let support = match &item.platforms {
                None => Support::Unconfirmed,
                Some(list) if list.iter().any(|p| p == PLATFORM) => Support::Rust,
                Some(_) => return None,
            };
            Some(UpdateNotice {
                group: item.group.clone(),
                key: item.key.clone(),
                current: installed.version.clone(),
                available: available.as_str().to_string(),
                support,
                bundled: installed.bundled,
                link: item
                    .link
                    .clone()
                    .filter(|l| l.starts_with("https://") && l.len() <= 255),
                license_needed: item.require_license && item.license_reason.as_deref().unwrap_or("none") != "none",
                blocked_below: item
                    .require_update_from
                    .as_deref()
                    .and_then(Version::parse)
                    .filter(|floor| *floor > current)
                    .map(|floor| floor.as_str().to_string()),
            })
        })
        .collect();
    found.sort_by(|a, b| (&a.group, &a.key).cmp(&(&b.group, &b.key)));
    found.dedup_by(|a, b| a.group == b.group && a.key == b.key);
    found
}

/// The notices of `kept` still due with what runs now (`local`): an extension updated or removed since the check is
/// left out, and one whose license was `accepted` since (`<Type>.<Key>`) no longer asks for it.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub fn still_due(kept: &[UpdateNotice], local: &[LocalItem], accepted: &[String]) -> Vec<UpdateNotice> {
    kept.iter()
        .filter(|notice| {
            let running = local
                .iter()
                .find(|item| item.group == notice.group && item.key == notice.key)
                .and_then(|item| Version::parse(&item.version));
            matches!((running, Version::parse(&notice.available)), (Some(running), Some(offered)) if offered > running)
        })
        .map(|notice| UpdateNotice {
            license_needed: notice.license_needed
                && !accepted
                    .iter()
                    .any(|key| *key == format!("{}.{}", notice.group, notice.key)),
            ..notice.clone()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(group: &str, key: &str, version: &str, bundled: bool) -> LocalItem {
        LocalItem {
            group: group.into(),
            key: key.into(),
            version: version.into(),
            bundled,
            license: None,
        }
    }

    fn remote(key: &str, version: &str, platforms: Option<&[&str]>) -> RemoteItem {
        RemoteItem {
            group: "Plugins".into(),
            key: key.into(),
            version: version.into(),
            platforms: platforms.map(|p| p.iter().map(|s| (*s).to_string()).collect()),
            link: Some("https://gp247.net/p".into()),
            require_license: false,
            license_reason: None,
            license_expire_at: None,
            require_update_from: None,
        }
    }

    #[test]
    fn only_newer_releases_for_this_platform_are_noticed() {
        let installed = [
            local("Plugins", "Rust", "1.0", false),
            local("Plugins", "Both", "1.0.0", true),
            local("Plugins", "PhpOnly", "1.0", false),
            local("Plugins", "Same", "1.2", false),
            local("Plugins", "Silent", "1.0", false),
        ];
        let answer = [
            remote("Rust", "1.1", Some(&["rust"])),
            remote("Both", "2.0", Some(&["php", "rust"])),
            remote("PhpOnly", "2.0", Some(&["php"])),
            remote("Same", "1.2.0", Some(&["rust"])),
            remote("Silent", "1.5", None),
            remote("NotInstalled", "9.0", None),
            remote("Rust", "garbage", None),
        ];
        let found = notices(&installed, &answer);
        let keys: Vec<_> = found.iter().map(|n| (n.key.as_str(), n.support, n.bundled)).collect();
        assert_eq!(
            keys,
            vec![
                ("Both", Support::Rust, true),
                ("Rust", Support::Rust, false),
                ("Silent", Support::Unconfirmed, false),
            ]
        );
        assert_eq!(found[1].available, "1.1");
        assert_eq!(found[1].current, "1.0");
    }

    #[test]
    fn product_links_must_be_https() {
        let mut item = remote("Rust", "2.0", None);
        item.link = Some("javascript:alert(1)".into());
        let found = notices(&[local("Plugins", "Rust", "1.0", false)], &[item]);
        assert_eq!(found[0].link, None);
    }

    #[test]
    fn license_verdicts_cover_only_items_whose_license_was_sent() {
        let mut paid = local("Plugins", "Paid", "1.0", false);
        paid.license = Some("KEY".into());
        let free = local("Plugins", "Free", "1.0", false);
        let mut expired = remote("Paid", "1.2", None);
        expired.require_license = true;
        expired.license_reason = Some("expired".into());
        expired.license_expire_at = Some("2025-01-01".into());
        let mut unsent = remote("Free", "1.2", None);
        unsent.require_license = true;
        let found = license_verdicts(&[paid.clone(), free], &[expired.clone(), expired, unsent]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, "Paid");
        assert!(!found[0].2.valid && found[0].2.expire.as_deref() == Some("2025-01-01"));
        let mut accepted = remote("Paid", "1.2", None);
        accepted.require_license = true;
        assert!(
            license_verdicts(&[paid], &[accepted])[0].2.valid,
            "no reason means accepted"
        );
    }

    #[test]
    fn a_notice_says_what_stands_before_the_update() {
        let running = [local("Plugins", "Paid", "1.0", false)];
        let mut item = remote("Paid", "3.0", Some(&["rust"]));
        assert_eq!(notices(&running, &[item.clone()])[0].blocked_below, None);
        item.require_license = true;
        item.license_reason = Some("required".into());
        item.require_update_from = Some("2.0".into());
        let notice = notices(&running, &[item.clone()]).remove(0);
        assert!(notice.license_needed);
        assert_eq!(notice.blocked_below.as_deref(), Some("2.0"));
        item.license_reason = Some("none".into());
        item.require_update_from = Some("1.0".into());
        let notice = notices(&running, &[item]).remove(0);
        assert!(!notice.license_needed && notice.blocked_below.is_none());
        let asking = UpdateNotice {
            license_needed: true,
            ..notice
        };
        let due = |accepted: &[String]| still_due(std::slice::from_ref(&asking), &running, accepted)[0].license_needed;
        assert!(due(&["Plugins.Other".into()]) && !due(&["Plugins.Paid".into()]));
    }

    #[test]
    fn a_kept_notice_ends_when_the_extension_changed() {
        let kept = notices(&[local("Plugins", "A", "1.0", false)], &[remote("A", "1.2", None)]);
        assert_eq!(still_due(&kept, &[local("Plugins", "A", "1.1", false)], &[]).len(), 1);
        assert!(still_due(&kept, &[local("Plugins", "A", "1.2.0", false)], &[]).is_empty());
        assert!(still_due(&kept, &[local("Templates", "A", "1.0", false)], &[]).is_empty());
        assert!(still_due(&kept, &[], &[]).is_empty());
    }
}
