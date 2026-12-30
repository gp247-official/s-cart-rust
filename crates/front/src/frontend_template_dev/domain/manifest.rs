//! `gp247.json` of a template package: the keys shared with the PHP platform plus the `jinja` section.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-template-package-format

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::package_rules::{valid_key, view_name};
use super::version::TemplateVersion;

/// Manifest of a template package. Keys other than `jinja` keep the names of the PHP manifest, so one file
/// describes a package on both platforms.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateManifest {
    /// Template key, also the directory name of the installed package.
    pub config_key: String,
    /// Display name.
    pub name: String,
    /// `MAJOR.MINOR[.PATCH]`.
    pub version: String,
    /// Author.
    #[serde(default)]
    pub auth: Option<String>,
    /// Author email.
    #[serde(default)]
    pub email: Option<String>,
    /// Author or product link.
    #[serde(default)]
    pub link: Option<String>,
    /// Preview image, relative to the package.
    #[serde(default)]
    pub image: Option<String>,
    /// Platform version the package needs (checked by the extension manager).
    #[serde(default)]
    pub require_core: Option<Value>,
    /// Oldest version this one may upgrade from (checked by the extension manager).
    #[serde(default)]
    pub min_update_from: Option<Value>,
    /// Extensions the package needs (checked by the extension manager).
    #[serde(default)]
    pub require_gp247_extensions: Option<Value>,
    /// Section for the Jinja edition of the package; absent in packages made only for PHP.
    #[serde(default)]
    pub jinja: Option<JinjaSection>,
}

/// The `jinja` section of the manifest.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JinjaSection {
    /// Major version of the data map the package targets, as a string (`"1"`).
    pub data_map: String,
    /// Screens the package provides (`screen/home`); the rest fall back to the platform base screens.
    #[serde(default)]
    pub screens: Vec<String>,
    /// Block views the package provides (`banner_image` for `views/blocks/banner_image.html`).
    #[serde(default)]
    pub blocks: Vec<String>,
    /// Options a store owner can set for the package.
    #[serde(default)]
    pub options: Vec<ThemeOption>,
}

/// One configurable option of a template.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ThemeOption {
    /// Option key, as templates read it from `theme.options`.
    pub key: String,
    /// Input type.
    #[serde(rename = "type")]
    pub kind: OptionKind,
    /// Translation key of the label.
    #[serde(default)]
    pub label: Option<String>,
    /// Value used until the store owner sets one.
    #[serde(default)]
    pub default: Value,
    /// Allowed values of a `select` option.
    #[serde(default)]
    pub choices: Option<Vec<String>>,
}

/// Input type of a [`ThemeOption`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OptionKind {
    /// Free text.
    Text,
    /// A colour such as `#2563eb`.
    Color,
    /// One of `choices`.
    Select,
    /// On or off.
    Boolean,
    /// A number.
    Number,
}

impl TemplateManifest {
    /// Parses `gp247.json`.
    ///
    /// Errors: the JSON error, as text, when the file is not a manifest.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(bytes).map_err(|error| format!("gp247.json is not a valid manifest: {error}"))
    }

    /// The parsed version, when valid.
    pub fn template_version(&self) -> Option<TemplateVersion> {
        TemplateVersion::parse(&self.version)
    }

    /// Checks the manifest against the rules of the package format and the data map versions this platform
    /// reads (`current` and `current - 1`). Returns every problem found, empty when the manifest is valid.
    ///
    /// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
    pub fn problems(&self, current_data_map: u32) -> Vec<String> {
        let mut problems = Vec::new();
        if !valid_key(&self.config_key) {
            problems.push(format!(
                "configKey `{}` must start with a letter and use 2-64 letters, digits, `_` or `-`",
                self.config_key
            ));
        }
        if self.name.trim().is_empty() {
            problems.push("name must not be empty".to_string());
        }
        if self.template_version().is_none() {
            problems.push(format!(
                "version `{}` must be MAJOR.MINOR or MAJOR.MINOR.PATCH",
                self.version
            ));
        }
        let Some(jinja) = &self.jinja else {
            problems
                .push("the manifest has no `jinja` section, so the package is not made for this platform".to_string());
            return problems;
        };
        match jinja.data_map.parse::<u32>() {
            Ok(version) if version == current_data_map || version + 1 == current_data_map => {}
            _ => problems.push(format!(
                "jinja.dataMap `{}` is not supported (this platform reads {} and {})",
                jinja.data_map,
                current_data_map,
                current_data_map.saturating_sub(1)
            )),
        }
        for screen in &jinja.screens {
            if view_name(&format!("{screen}.html")).is_none() {
                problems.push(format!(
                    "jinja.screens entry `{screen}` is not a view name such as `screen/home`"
                ));
            }
        }
        for block in &jinja.blocks {
            if !valid_name(block) {
                problems.push(format!(
                    "jinja.blocks entry `{block}` must use lowercase letters, digits and `_`"
                ));
            }
        }
        for option in &jinja.options {
            problems.extend(option_problems(option));
        }
        problems
    }
}

fn option_problems(option: &ThemeOption) -> Vec<String> {
    let mut problems = Vec::new();
    if !valid_name(&option.key) {
        problems.push(format!(
            "option key `{}` must use lowercase letters, digits and `_`",
            option.key
        ));
    }
    let default_ok = match option.kind {
        OptionKind::Text => option.default.is_string() || option.default.is_null(),
        OptionKind::Color => option.default.as_str().is_some_and(is_color),
        OptionKind::Boolean => option.default.is_boolean(),
        OptionKind::Number => option.default.is_number(),
        OptionKind::Select => match (&option.choices, option.default.as_str()) {
            (Some(choices), Some(value)) => !choices.is_empty() && choices.iter().any(|choice| choice == value),
            _ => false,
        },
    };
    if !default_ok {
        problems.push(format!(
            "option `{}` has a default that does not fit its type",
            option.key
        ));
    }
    problems
}

/// `#rgb` or `#rrggbb`.
fn is_color(value: &str) -> bool {
    value.len() > 1
        && matches!(value.len(), 4 | 7)
        && value.starts_with('#')
        && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Lowercase letters, digits and `_`, starting with a letter, at most 64 characters.
pub(crate) fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=64).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(jinja: &str) -> TemplateManifest {
        let text = format!(
            r#"{{"configKey":"Mini","name":"Mini","version":"1.0","auth":"Someone","requireCore":">=1.0"{jinja}}}"#
        );
        TemplateManifest::parse(text.as_bytes()).unwrap()
    }

    const JINJA: &str = r##","jinja":{"dataMap":"1","screens":["screen/home"],"blocks":["banner_image"],
        "options":[{"key":"primary_color","type":"color","label":"theme.primary_color","default":"#2563eb"},
                   {"key":"layout","type":"select","default":"wide","choices":["wide","boxed"]}]}"##;

    #[test]
    fn a_complete_manifest_has_no_problems() {
        let manifest = manifest(JINJA);
        assert!(manifest.problems(1).is_empty(), "{:?}", manifest.problems(1));
        assert_eq!(manifest.template_version().unwrap().as_str(), "1.0");
    }

    #[test]
    fn a_manifest_without_jinja_is_refused() {
        let problems = manifest("").problems(1);
        assert!(
            problems.iter().any(|p| p.contains("no `jinja` section")),
            "{problems:?}"
        );
    }

    #[test]
    fn accepts_the_current_and_previous_data_map_only() {
        let manifest = manifest(JINJA);
        assert!(manifest.problems(2).is_empty());
        assert!(manifest.problems(3).iter().any(|p| p.contains("dataMap")));
    }

    #[test]
    fn reports_every_bad_field() {
        let text = r#"{"configKey":"1bad","name":" ","version":"1","jinja":{"dataMap":"x","screens":["../x"],
            "blocks":["Bad-Name"],"options":[{"key":"c","type":"color","default":"red"},
            {"key":"s","type":"select","default":"z","choices":["a"]},{"key":"n","type":"number","default":"1"}]}}"#;
        let problems = TemplateManifest::parse(text.as_bytes()).unwrap().problems(1);
        assert_eq!(problems.len(), 9, "{problems:?}");
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(TemplateManifest::parse(b"{").is_err());
        assert!(TemplateManifest::parse(br#"{"name":"x"}"#).is_err());
    }

    #[test]
    fn colors_and_names() {
        assert!(is_color("#fff") && is_color("#2563EB"));
        assert!(!is_color("#ff") && !is_color("2563eb") && !is_color("#gggggg"));
        assert!(valid_name("banner_image") && !valid_name("_x") && !valid_name(""));
    }
}
