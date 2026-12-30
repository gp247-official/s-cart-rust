//! Codes of every refusal of the extension pipeline and lifecycle, shared by the admin screens, the CLI envelope
//! and the extension log. Codes reused from S-Cart PHP keep their PHP spelling.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-story US-plugin-manager-manifest-contract
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events

use std::fmt;

use serde::Serialize;

/// Why a package or an operation was refused.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemCode {
    /// The manifest is missing, not JSON, or a key has the wrong type or value (PHP).
    InvalidManifest,
    /// The package type (`configGroup` / `tier`) differs from the type being installed (PHP).
    TypeMismatch,
    /// This version is already installed (PHP).
    AlreadyInstalled,
    /// The extension is registered but its version directory is missing (PHP).
    OrphanSourceMissing,
    /// The key in the manifest differs from the key asked for (PHP).
    KeyMismatch,
    /// A directory that is not installed can only be removed with an explicit purge (PHP).
    NotInstalledUsePurge,
    /// `requireCore` or `requireGp247Extensions` is not satisfied (PHP `not_compatible`).
    NotCompatible,
    /// The signing key is unknown or revoked, or the package carries no signature.
    SignatureUntrusted,
    /// The signature does not verify over `checksums.json`.
    SignatureInvalid,
    /// A file differs from its checksum.
    ChecksumMismatch,
    /// A file of the package is not listed in `checksums.json`.
    UnlistedFile,
    /// A file listed in `checksums.json` is not in the package.
    MissingFile,
    /// A zip entry is a link, a device, encrypted, or has an unsafe name.
    UnsafeEntry,
    /// Two entries have the same name when case is ignored.
    DuplicateEntry,
    /// Too many entries, or a file / the package is too large.
    PackageTooLarge,
    /// An entry expands more than the allowed ratio.
    CompressionRatio,
    /// An entry uses a compression method other than stored / deflate.
    UnsupportedCompression,
    /// The package root is wrapped in an extra folder, or `gp247.json` is not at the root.
    InvalidLayout,
    /// A file type the tier does not allow (code, scripts outside `public/`, …).
    FileNotAllowed,
    /// `manifestVersion` is outside the versions this core reads.
    ManifestVersionUnsupported,
    /// `platforms` does not name `rust`.
    PlatformUnsupported,
    /// A permission outside the vocabulary of the package tier.
    PermissionOutOfTier,
    /// The package uses something it did not declare a permission for.
    PermissionUndeclared,
    /// The permissions approved are not the ones awaiting approval.
    ApprovalStale,
    /// The version is lower than the one in use.
    DowngradeRefused,
    /// `minUpdateFrom` of the new version is above the version in use.
    UpdateFromTooOld,
    /// A store uses this template.
    TemplateInUse,
    /// The extension is protected and cannot be disabled or removed.
    ExtensionProtected,
    /// Another operation on the same extension is running.
    Busy,
    /// No extension, version or key with this name.
    NotFound,
    /// The operation does not apply to the extension in its current state.
    ActionNotAllowed,
    /// The key, or a setting key it derives, belongs to the core or to another extension.
    KeyReserved,
    /// The new version is signed by another key than the running one.
    SignerChanged,
    /// Only an orphan's registration can be forgotten; an extension with its files is uninstalled (PHP).
    NotOrphanUseUninstall,
    /// The service URL is malformed, not https, carries credentials or points at a blocked address (B5b).
    ServiceAddressBlocked,
    /// The service did not answer (B5b).
    ServiceUnreachable,
    /// The service answered with an unsigned, forged, oversized or unreadable response (B5b).
    ServiceBadResponse,
    /// The shared key is too short or has characters outside printable ASCII (B5b).
    ServiceSecretInvalid,
    /// The new shared key is the one already in use.
    ServiceSecretUnchanged,
    /// The saved shared key cannot be read, as after a change of `GP247_SECRET_KEY`; it has to be entered anew.
    ServiceSecretUnreadable,
    /// The service provides a capability this binary does not know (B5b).
    CapabilityUnknown,
    /// The service implements a capability version outside N / N-1 (B5b).
    CapabilityVersionUnsupported,
    /// The marketplace is turned off.
    MarketplaceOff,
    /// This binary holds no marketplace key to check a package with.
    MarketplaceNoKeys,
    /// This site is not connected to the marketplace.
    MarketplaceNotConnected,
    /// The marketplace does not answer.
    MarketplaceUnreachable,
    /// The marketplace refused the connection of this site.
    MarketplaceRefused,
    /// The marketplace gave an unexpected answer.
    MarketplaceBadResponse,
    /// A paid extension needs a license.
    LicenseRequired,
    /// The license does not cover the extension; the detail says why.
    LicenseRefused,
    /// A license cannot be kept: no key to encrypt it with.
    SecretKeyMissing,
    /// An update was asked for something that is not installed.
    NotInstalled,
    /// The tier is reserved for a newer S-Cart.
    TierUnsupported,
}

impl ProblemCode {
    /// The stable snake_case code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidManifest => "invalid_manifest",
            Self::TypeMismatch => "type_mismatch",
            Self::AlreadyInstalled => "already_installed",
            Self::OrphanSourceMissing => "orphan_source_missing",
            Self::KeyMismatch => "key_mismatch",
            Self::NotInstalledUsePurge => "not_installed_use_purge",
            Self::NotCompatible => "not_compatible",
            Self::SignatureUntrusted => "signature_untrusted",
            Self::SignatureInvalid => "signature_invalid",
            Self::ChecksumMismatch => "checksum_mismatch",
            Self::UnlistedFile => "unlisted_file",
            Self::MissingFile => "missing_file",
            Self::UnsafeEntry => "unsafe_entry",
            Self::DuplicateEntry => "duplicate_entry",
            Self::PackageTooLarge => "package_too_large",
            Self::CompressionRatio => "compression_ratio",
            Self::UnsupportedCompression => "unsupported_compression",
            Self::InvalidLayout => "invalid_layout",
            Self::FileNotAllowed => "file_not_allowed",
            Self::ManifestVersionUnsupported => "manifest_version_unsupported",
            Self::PlatformUnsupported => "platform_unsupported",
            Self::PermissionOutOfTier => "permission_out_of_tier",
            Self::PermissionUndeclared => "permission_undeclared",
            Self::ApprovalStale => "approval_stale",
            Self::DowngradeRefused => "downgrade_refused",
            Self::UpdateFromTooOld => "update_from_too_old",
            Self::TemplateInUse => "template_in_use",
            Self::ExtensionProtected => "extension_protected",
            Self::Busy => "busy",
            Self::NotFound => "not_found",
            Self::ActionNotAllowed => "action_not_allowed",
            Self::KeyReserved => "key_reserved",
            Self::SignerChanged => "signer_changed",
            Self::NotOrphanUseUninstall => "not_orphan_use_uninstall",
            Self::ServiceAddressBlocked => "service_address_blocked",
            Self::ServiceUnreachable => "service_unreachable",
            Self::ServiceBadResponse => "service_bad_response",
            Self::ServiceSecretInvalid => "service_secret_invalid",
            Self::ServiceSecretUnchanged => "service_secret_unchanged",
            Self::ServiceSecretUnreadable => "service_secret_unreadable",
            Self::CapabilityUnknown => "capability_unknown",
            Self::CapabilityVersionUnsupported => "capability_version_unsupported",
            Self::MarketplaceOff => "marketplace_off",
            Self::MarketplaceNoKeys => "marketplace_no_keys",
            Self::MarketplaceNotConnected => "marketplace_not_connected",
            Self::MarketplaceUnreachable => "marketplace_unreachable",
            Self::MarketplaceRefused => "marketplace_refused",
            Self::MarketplaceBadResponse => "marketplace_bad_response",
            Self::LicenseRequired => "license_required",
            Self::LicenseRefused => "license_refused",
            Self::SecretKeyMissing => "secret_key_missing",
            Self::NotInstalled => "not_installed",
            Self::TierUnsupported => "tier_unsupported",
        }
    }
}

impl fmt::Display for ProblemCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One problem: its code and a detail naming the key, field or package-relative path concerned. Details never
/// carry server paths, SQL or secrets.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageProblem {
    /// Problem code.
    pub code: ProblemCode,
    /// What it concerns (field, permission, relative path…).
    pub detail: String,
}

impl PackageProblem {
    /// A problem with `code` about `detail`.
    pub fn new(code: ProblemCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for PackageProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.detail.is_empty() {
            write!(f, "{}", self.code)
        } else {
            write!(f, "{}: {}", self.code, self.detail)
        }
    }
}

/// The first code of `problems` (the one reported as the operation's error code), `None` when empty.
pub fn first_code(problems: &[PackageProblem]) -> Option<ProblemCode> {
    problems.first().map(|problem| problem.code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_serialize_as_their_snake_case_names() {
        for code in [
            ProblemCode::InvalidManifest,
            ProblemCode::NotInstalledUsePurge,
            ProblemCode::ManifestVersionUnsupported,
            ProblemCode::Busy,
            ProblemCode::KeyReserved,
            ProblemCode::SignerChanged,
            ProblemCode::NotOrphanUseUninstall,
            ProblemCode::MarketplaceNoKeys,
            ProblemCode::LicenseRefused,
            ProblemCode::SecretKeyMissing,
            ProblemCode::TierUnsupported,
        ] {
            assert_eq!(serde_json::to_value(code).unwrap(), code.as_str());
        }
    }

    #[test]
    fn a_problem_shows_its_code_and_detail() {
        assert_eq!(
            PackageProblem::new(ProblemCode::MissingFile, "views/a.html").to_string(),
            "missing_file: views/a.html"
        );
        assert_eq!(PackageProblem::new(ProblemCode::Busy, "").to_string(), "busy");
        assert_eq!(first_code(&[]), None);
    }
}
