//! Which installed package renders a store: the store's template key, else the default key, at the highest valid
//! installed version; nothing installed means the platform base screens only.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-template-vendor-resident
// @aidlc-adr ADR-frontend-template-dev-screen-resolution-fallback

use std::collections::BTreeMap;
use std::path::Path;

use gp247_core::kernel::StoreId;
use laravel::db::{self, col};

use super::theme_engine::InstalledPackage;
use crate::frontend_template_dev::domain::data_map::DataMap;
use crate::frontend_template_dev::domain::manifest::TemplateManifest;
use crate::frontend_template_dev::domain::package_rules::valid_key;
use crate::frontend_template_dev::domain::version::TemplateVersion;

/// Highest valid installed version of every template key.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstalledIndex {
    packages: BTreeMap<String, InstalledPackage>,
}

impl InstalledIndex {
    /// The package of `key`, when one valid version is installed.
    pub fn get(&self, key: &str) -> Option<&InstalledPackage> {
        self.packages.get(key)
    }

    /// The package that renders a store whose template key is `store_key`: that key when installed, else
    /// `default_key` when installed, else `None` (base screens only).
    pub fn choose(&self, store_key: Option<&str>, default_key: &str) -> Option<&InstalledPackage> {
        store_key
            .filter(|key| !key.is_empty())
            .and_then(|key| self.get(key))
            .or_else(|| self.get(default_key))
    }

    /// Installed keys.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.packages.keys().map(String::as_str)
    }

    /// This index with the templates shipped in the binary: for each key the higher version wins, and an installed
    /// version equal to the shipped one wins (the owner installed it on purpose).
    ///
    /// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
    // @aidlc-adr ADR-frontend-template-dev-bundled-default-template
    #[must_use]
    pub fn with_bundled(mut self, bundled: &[InstalledPackage]) -> Self {
        for package in bundled {
            let newer = self
                .packages
                .get(&package.key)
                .is_none_or(|installed| package.version > installed.version);
            if newer {
                self.packages.insert(package.key.clone(), package.clone());
            }
        }
        self
    }
}

/// Reads `<storage>/<key>/<version>/` and keeps, per key, the highest version whose manifest is valid and names
/// that key and version. Unreadable or invalid versions are skipped (and logged), so one broken upload never
/// takes the storefront down.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub fn scan_installed(storage: &Path) -> InstalledIndex {
    let mut index = InstalledIndex::default();
    let Ok(keys) = std::fs::read_dir(storage) else {
        return index;
    };
    for key_dir in keys.flatten() {
        let key = key_dir.file_name().to_string_lossy().into_owned();
        if !valid_key(&key) || !key_dir.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let Ok(versions) = std::fs::read_dir(key_dir.path()) else {
            continue;
        };
        let best = versions
            .flatten()
            .filter_map(|entry| installed_version(&key, &entry.path()))
            // WHY the text as tie-break: `1.2` and `1.2.0` compare equal, and directory order is not stable.
            .max_by(|a, b| {
                a.version
                    .cmp(&b.version)
                    .then_with(|| a.version.as_str().cmp(b.version.as_str()))
            });
        if let Some(package) = best {
            index.packages.insert(key, package);
        }
    }
    index
}

/// Versions the plugin manager serves: template key → version directory name.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub type TemplateSelection = BTreeMap<String, String>;

/// Like [`scan_installed`], but only the version `selection` names for each key; versions on disk without an
/// activation are not served.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn scan_installed_selected(storage: &Path, selection: &TemplateSelection) -> InstalledIndex {
    let mut index = InstalledIndex::default();
    for (key, version) in selection {
        if !valid_key(key) || TemplateVersion::parse(version).is_none() {
            continue;
        }
        if let Some(package) = installed_version(key, &storage.join(key).join(version)) {
            index.packages.insert(key.clone(), package);
        }
    }
    index
}

/// The package in `dir` when it is a valid installed version of `key`.
fn installed_version(key: &str, dir: &Path) -> Option<InstalledPackage> {
    let name = dir.file_name()?.to_str()?;
    let version = TemplateVersion::parse(name)?;
    if !std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir()) {
        return None;
    }
    let manifest = std::fs::read(dir.join("gp247.json"))
        .ok()
        .and_then(|bytes| TemplateManifest::parse(&bytes).ok());
    let Some(manifest) = manifest else {
        tracing::warn!(
            template = key,
            version = name,
            "installed template has no readable manifest; skipped"
        );
        return None;
    };
    let problems = manifest.problems(DataMap::embedded().version);
    if !problems.is_empty() || manifest.config_key != key || manifest.template_version().as_ref() != Some(&version) {
        tracing::warn!(
            template = key,
            version = name,
            ?problems,
            "installed template is invalid; skipped"
        );
        return None;
    }
    InstalledPackage::from_manifest(&manifest, dir.to_path_buf())
}

/// Template key set on `store` (`gp247_admin_store.template`), `None` when empty or the store is unknown.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub async fn store_template_key(store: &StoreId) -> laravel::Result<Option<String>> {
    let keys = db::table("gp247_admin_store")
        .filter(col("id").eq(store.as_str()))
        .pluck::<Option<String>>("template")
        .await?;
    Ok(keys.into_iter().flatten().find(|key| !key.trim().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A storage directory removed when dropped.
    struct Storage(std::path::PathBuf);

    impl std::ops::Deref for Storage {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Storage {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn storage() -> Storage {
        let dir = std::env::temp_dir().join(format!("gp247-scan-{}", laravel::str::random(12)));
        std::fs::create_dir_all(&dir).unwrap();
        Storage(dir)
    }

    fn install(storage: &Path, key: &str, dir: &str, manifest: &str) {
        let root = storage.join(key).join(dir);
        std::fs::create_dir_all(root.join("views")).unwrap();
        std::fs::write(root.join("gp247.json"), manifest).unwrap();
    }

    fn manifest(key: &str, version: &str) -> String {
        format!(
            r##"{{"configKey":"{key}","name":"{key}","version":"{version}","jinja":{{"dataMap":"1",
            "options":[{{"key":"primary_color","type":"color","default":"#112233"}}]}}}}"##
        )
    }

    #[test]
    fn equal_versions_spelled_differently_resolve_the_same_way_every_time() {
        let storage = storage();
        install(&storage, "Mini", "1.2", &manifest("Mini", "1.2"));
        install(&storage, "Mini", "1.2.0", &manifest("Mini", "1.2.0"));
        for _ in 0..3 {
            let index = scan_installed(&storage);
            assert_eq!(index.get("Mini").unwrap().version.as_str(), "1.2.0");
        }
    }

    #[test]
    fn keeps_the_highest_valid_version_of_each_key() {
        let storage = storage();
        install(&storage, "Mini", "1.0", &manifest("Mini", "1.0"));
        install(&storage, "Mini", "1.10", &manifest("Mini", "1.10"));
        install(&storage, "Mini", "1.9", &manifest("Mini", "1.9"));
        install(&storage, "Mini", "2.0", &manifest("Other", "2.0"));
        install(&storage, "Mini", "3.0", "{broken");
        install(&storage, "Mini", "4.0", &manifest("Mini", "4.1"));
        install(&storage, "Mini", ".staging-5.0", &manifest("Mini", "5.0"));
        install(&storage, "bad key", "1.0", &manifest("bad key", "1.0"));
        let index = scan_installed(&storage);
        let mini = index.get("Mini").unwrap();
        assert_eq!(mini.version.as_str(), "1.10");
        assert_eq!(mini.options["primary_color"], "#112233");
        assert_eq!(index.keys().collect::<Vec<_>>(), ["Mini"]);
    }

    #[test]
    fn chooses_the_store_key_then_the_default_then_nothing() {
        let storage = storage();
        install(&storage, "Mini", "1.0", &manifest("Mini", "1.0"));
        install(&storage, "Shop", "1.0", &manifest("Shop", "1.0"));
        let index = scan_installed(&storage);
        assert_eq!(index.choose(Some("Shop"), "Mini").unwrap().key, "Shop");
        assert_eq!(index.choose(Some("Missing"), "Mini").unwrap().key, "Mini");
        assert_eq!(index.choose(None, "Mini").unwrap().key, "Mini");
        assert!(index.choose(Some(""), "None").is_none());
        assert!(scan_installed(&storage.join("missing")).get("Mini").is_none());
    }

    #[test]
    fn a_shipped_template_serves_unless_a_higher_or_equal_version_is_installed() {
        let storage = storage();
        install(&storage, "Mini", "1.0", &manifest("Mini", "1.0"));
        install(&storage, "Shop", "2.0", &manifest("Shop", "2.0"));
        install(&storage, "Full", "1.0", &manifest("Full", "1.0"));
        let shipped = storage.join("shipped");
        let bundled: Vec<InstalledPackage> = [("Mini", "1.1"), ("Shop", "1.9"), ("Full", "1.0.0"), ("Front", "1.0")]
            .into_iter()
            .map(|(key, version)| {
                let manifest = TemplateManifest::parse(manifest(key, version).as_bytes()).unwrap();
                InstalledPackage::from_manifest(&manifest, shipped.join(key)).unwrap()
            })
            .collect();
        let index = scan_installed(&storage).with_bundled(&bundled);
        let from = |key: &str| {
            let package = index.get(key).unwrap();
            (package.version.as_str().to_string(), package.root.starts_with(&shipped))
        };
        assert_eq!(from("Mini"), ("1.1".to_string(), true), "shipped is newer");
        assert_eq!(from("Shop"), ("2.0".to_string(), false), "installed is newer");
        assert_eq!(
            from("Full"),
            ("1.0".to_string(), false),
            "equal versions: the installed one"
        );
        assert_eq!(from("Front"), ("1.0".to_string(), true), "only shipped");
    }

    #[test]
    fn with_the_plugin_manager_only_the_activated_version_is_served() {
        let storage = storage();
        install(&storage, "Mini", "1.0", &manifest("Mini", "1.0"));
        install(&storage, "Mini", "2.0", &manifest("Mini", "2.0"));
        install(&storage, "Shop", "1.0", &manifest("Shop", "1.0"));
        install(&storage, "Bad", "1.0", &manifest("Other", "1.0"));
        let selection: TemplateSelection = [
            ("Mini".to_string(), "1.0".to_string()),
            ("Bad".to_string(), "1.0".to_string()),
            ("Gone".to_string(), "1.0".to_string()),
            ("bad key".to_string(), "1.0".to_string()),
            ("Shop".to_string(), "../x".to_string()),
        ]
        .into_iter()
        .collect();
        let index = scan_installed_selected(&storage, &selection);
        assert_eq!(index.get("Mini").unwrap().version.as_str(), "1.0");
        assert_eq!(index.keys().collect::<Vec<_>>(), ["Mini"]);
    }
}
