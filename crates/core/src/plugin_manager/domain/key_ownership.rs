//! Which `gp247_admin_config` keys an extension writes, and whether they already belong to someone else. An
//! extension writes its flag `<Key>` (one row per store), `<Key>_installed_version` and one `<Key>_<param>` per
//! declared setting; none of them may take a row of the core or of another extension, and two extension keys
//! may not derive the same setting key (`Foo` + `bar_baz` and `Foo_bar` + `baz`).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-plugin-manager-manifest-contract
// @aidlc-adr ADR-plugin-manager-extension-state-storage

use super::manifest::INSTALLED_VERSION_SUFFIX;
use super::tier::ExtensionGroup;

/// One existing `gp247_admin_config` row, as far as ownership goes.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigRow {
    /// `key` column.
    pub key: String,
    /// `group` column (empty when null).
    pub group: String,
    /// `code` column (empty when null).
    pub code: String,
}

/// `<Key>_installed_version`.
///
/// AI-DLC: unit plugin-manager · story US-PLG-local-update-data-converge
pub fn installed_version_key(key: &str) -> String {
    format!("{key}{INSTALLED_VERSION_SUFFIX}")
}

/// `code` of the rows a plugin's configuration form writes: `<Key>_config`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn config_form_code(key: &str) -> String {
    format!("{key}_config")
}

/// Every configuration key extension `key` writes with settings `params`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn managed_keys(key: &str, params: &[String]) -> Vec<String> {
    let mut keys = vec![key.to_string(), installed_version_key(key)];
    keys.extend(params.iter().map(|param| format!("{key}_{param}")));
    keys
}

/// Whether two extension keys can derive the same configuration key: equal, or one is the other followed by
/// `_`. Case is ignored: on case-insensitive file systems both keys would share one storage folder.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn keys_overlap(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
    let prefixed = |long: &str, short: &str| long.strip_prefix(short).is_some_and(|rest| rest.starts_with('_'));
    a == b || prefixed(&a, &b) || prefixed(&b, &a)
}

/// Keys of `rows` extension `(group, key)` with settings `params` would take from someone else: its flag held by
/// another group, `<Key>_installed_version` not written by the core for an extension (`version_code`), or a
/// `<Key>_<param>` not written by its own configuration form.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn foreign_rows(
    group: ExtensionGroup,
    key: &str,
    params: &[String],
    rows: &[ConfigRow],
    version_code: &str,
) -> Vec<String> {
    let version_key = installed_version_key(key);
    let form_code = config_form_code(key);
    let mut foreign: Vec<String> = rows
        .iter()
        .filter(|row| {
            if row.key == key {
                row.group != group.as_str()
            } else if row.key == version_key {
                row.code != version_code
            } else if params.iter().any(|param| row.key == format!("{key}_{param}")) {
                row.code != form_code
            } else {
                false
            }
        })
        .map(|row| row.key.clone())
        .collect();
    foreign.sort();
    foreign.dedup();
    foreign
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, group: &str, code: &str) -> ConfigRow {
        ConfigRow {
            key: key.into(),
            group: group.into(),
            code: code.into(),
        }
    }

    #[test]
    fn an_extension_writes_its_flag_its_version_and_its_settings() {
        assert_eq!(
            managed_keys("Banner", &["text".into()]),
            ["Banner", "Banner_installed_version", "Banner_text"]
        );
        assert_eq!(config_form_code("Banner"), "Banner_config");
    }

    #[test]
    fn keys_overlap_when_one_derives_the_others_settings() {
        assert!(keys_overlap("Foo", "Foo"));
        assert!(keys_overlap("Foo", "foo"));
        assert!(keys_overlap("Foo", "Foo_bar"));
        assert!(keys_overlap("foo_bar", "Foo"));
        assert!(!keys_overlap("Foo", "Foobar"));
        assert!(!keys_overlap("Foo-x", "Foo"));
    }

    #[test]
    fn rows_of_the_core_or_of_another_extension_are_foreign() {
        let params = vec!["host".to_string(), "token".to_string()];
        let rows = [
            row("smtp", "", "smtp_config"),
            row("smtp_installed_version", "", "env"),
            row("smtp_host", "", "env_mail"),
            row("smtp_token", "Plugins", "smtp_config"),
            row("smtp_other", "", "env_mail"),
        ];
        assert_eq!(
            foreign_rows(ExtensionGroup::Plugins, "smtp", &params, &rows, "extension_version"),
            ["smtp", "smtp_host", "smtp_installed_version"]
        );
    }

    #[test]
    fn the_extensions_own_rows_are_not_foreign() {
        let rows = [
            row("Banner", "Plugins", "Other"),
            row("Banner_installed_version", "", "extension_version"),
            row("Banner_text", "global", "Banner_config"),
        ];
        assert!(
            foreign_rows(
                ExtensionGroup::Plugins,
                "Banner",
                &["text".into()],
                &rows,
                "extension_version"
            )
            .is_empty()
        );
        assert_eq!(
            foreign_rows(ExtensionGroup::Templates, "Banner", &[], &rows, "extension_version"),
            ["Banner"]
        );
    }
}
