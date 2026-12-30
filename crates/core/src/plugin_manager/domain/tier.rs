//! The four extension tiers of S-Cart Rust and the two PHP extension groups they belong to.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-extension-tier-model

use std::fmt;

use serde::Serialize;

/// PHP `configGroup`: the admin section and `gp247_admin_config.group` of an extension.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum ExtensionGroup {
    /// `Plugins`.
    Plugins,
    /// `Templates`.
    Templates,
}

impl ExtensionGroup {
    /// The PHP spelling (`Plugins` / `Templates`), also the `gp247_admin_config.group` value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Plugins => "Plugins",
            Self::Templates => "Templates",
        }
    }

    /// Parses the PHP spelling.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "Plugins" => Some(Self::Plugins),
            "Templates" => Some(Self::Templates),
            _ => None,
        }
    }

    /// Parses the URL / CLI spelling (`plugin` / `template`, plural accepted, any case).
    pub fn from_slug(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "plugin" | "plugins" => Some(Self::Plugins),
            "template" | "templates" => Some(Self::Templates),
            _ => None,
        }
    }

    /// The URL / CLI spelling (`plugin` / `template`).
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Plugins => "plugin",
            Self::Templates => "template",
        }
    }
}

impl fmt::Display for ExtensionGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Extension tier (manifest `tier`).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// P0: Jinja views and assets, data only.
    Template,
    /// P1: a manifest of declared surfaces (menu, config form, partials, language), no code.
    Declarative,
    /// P2: an external HTTP service (B5b).
    Service,
    /// P4: a crate compiled into the binary, switched on and off from the admin (B5b).
    Bundled,
}

impl Tier {
    /// The manifest spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Template => "template",
            Self::Declarative => "declarative",
            Self::Service => "service",
            Self::Bundled => "bundled",
        }
    }

    /// Parses the manifest spelling.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "template" => Some(Self::Template),
            "declarative" => Some(Self::Declarative),
            "service" => Some(Self::Service),
            "bundled" => Some(Self::Bundled),
            _ => None,
        }
    }

    /// Short label used in the catalog (`P0`, `P1`, `P2`, `P4`).
    pub const fn label(self) -> &'static str {
        match self {
            Self::Template => "P0",
            Self::Declarative => "P1",
            Self::Service => "P2",
            Self::Bundled => "P4",
        }
    }

    /// The group packages of this tier belong to.
    pub const fn group(self) -> ExtensionGroup {
        match self {
            Self::Template => ExtensionGroup::Templates,
            _ => ExtensionGroup::Plugins,
        }
    }

    /// Whether packages of this tier are installed from an uploaded or local package.
    pub const fn installs_from_package(self) -> bool {
        matches!(self, Self::Template | Self::Declarative)
    }
}

/// Tier names of the shared manifest a newer S-Cart will run; this one refuses them as `tier_unsupported`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
pub const RESERVED_TIERS: [&str; 1] = ["wasm"];

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_and_tiers_round_trip_their_spellings() {
        for group in [ExtensionGroup::Plugins, ExtensionGroup::Templates] {
            assert_eq!(ExtensionGroup::parse(group.as_str()), Some(group));
            assert_eq!(ExtensionGroup::from_slug(group.slug()), Some(group));
            assert_eq!(group.to_string(), group.as_str());
        }
        assert_eq!(ExtensionGroup::from_slug("Templates"), Some(ExtensionGroup::Templates));
        assert_eq!(ExtensionGroup::parse("plugins"), None);
        assert_eq!(ExtensionGroup::from_slug("x"), None);
        for tier in [Tier::Template, Tier::Declarative, Tier::Service, Tier::Bundled] {
            assert_eq!(Tier::parse(tier.as_str()), Some(tier));
            assert_eq!(tier.to_string(), tier.as_str());
        }
        assert_eq!(Tier::parse("P0"), None);
    }

    #[test]
    fn only_templates_belong_to_the_templates_group_and_only_p0_p1_install_from_packages() {
        assert_eq!(Tier::Template.group(), ExtensionGroup::Templates);
        assert_eq!(Tier::Bundled.group(), ExtensionGroup::Plugins);
        assert!(Tier::Template.installs_from_package() && Tier::Declarative.installs_from_package());
        assert!(!Tier::Service.installs_from_package() && !Tier::Bundled.installs_from_package());
        assert_eq!(
            [Tier::Template, Tier::Declarative, Tier::Service, Tier::Bundled].map(Tier::label),
            ["P0", "P1", "P2", "P4"]
        );
    }
}
