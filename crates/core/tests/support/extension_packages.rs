//! Extension packages built while the test runs: a declarative plugin (P1) written into a scratch directory,
//! changed as each test needs, signed with a key generated for the run and trusted by the store; plus a test
//! application whose extension directories live in scratch directories of their own.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-story US-plugin-manager-extension-tiers

#![allow(dead_code)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use gp247_core::admin_shell::AdminUser;
use gp247_core::plugin_manager::application::lifecycle::{
    ExtensionLifecycle, LifecycleError, LifecycleResult, PackageSource, Staged,
};
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::testing::extensions::{activate, lifecycle, resign, scratch_dir, signed_copy};
use laravel::db::col;
use laravel::foundation::ApplicationBuilder;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// Admin path of the extension screen.
pub const SCREEN: &str = "/gp247_admin/extension";

/// The core test application with plugin and staging directories in a scratch directory of its own.
pub fn configure() -> ApplicationBuilder {
    let root = scratch_dir("gp247-core-extensions");
    super::configure()
        .with_env(
            "GP247_PLUGIN_STORAGE",
            root.join("plugins").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_EXTENSION_STAGING",
            root.join(".staging").to_string_lossy().into_owned(),
        )
}

/// Creates one isolated application per test.
pub fn create() -> Application {
    configure().create()
}

/// Test application with a secret key, so secret settings of plugins can be stored.
pub fn create_with_secret_key() -> Application {
    static KEY: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::Aes256Gcm));
    configure().with_env("GP247_SECRET_KEY", KEY.as_str()).create()
}

/// A declarative plugin package being written.
pub struct Package {
    dir: PathBuf,
    manifest: Value,
}

impl Package {
    /// Plugin `key` at `version`: one storefront block, an admin menu entry and a configuration form, per store,
    /// with the three permissions those need.
    pub fn plugin(key: &str, version: &str) -> Self {
        let lower = key.to_ascii_lowercase();
        let package = Self {
            dir: scratch_dir("gp247-test-packages").join(key),
            manifest: json!({
                "manifestVersion": 1,
                "platforms": ["php", "rust"],
                "tier": "declarative",
                "configGroup": "Plugins",
                "configKey": key,
                "configCode": "Other",
                "name": format!("{key} plugin"),
                "version": version,
                "auth": "Test",
                "storeScope": "store",
                "permissions": ["admin.menu", "admin.config", "storefront.blocks"],
                "admin": {
                    "menu": [{"key": "settings", "label": format!("ext.{key}.menu"), "icon": "fa fa-flag", "parent": "extension", "order": 5}],
                    "config": {"sections": [{"id": "main", "title": format!("ext.{key}.title"), "fields": [
                        {"key": "text", "label": format!("ext.{key}.text"), "type": "text", "default": "Hello"},
                        {"key": "token", "label": format!("ext.{key}.token"), "type": "secret", "scope": "global"}
                    ]}]}
                }
            }),
        };
        package.file(
            &format!("views/blocks/{lower}_banner.html"),
            &format!("<div class=\"{lower}-banner\">{{{{ store.name }}}}</div>"),
        )
    }

    /// Changes the manifest.
    pub fn manifest(mut self, change: impl FnOnce(&mut Value)) -> Self {
        change(&mut self.manifest);
        self
    }

    /// Adds (or replaces) file `path` with `content`.
    pub fn file(self, path: &str, content: &str) -> Self {
        let target = self.dir.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).expect("create package directory");
        }
        fs::write(&target, content).expect("write package file");
        self
    }

    /// Writes the manifest and returns the unsigned package directory.
    pub fn build(self) -> PathBuf {
        fs::create_dir_all(&self.dir).expect("create package directory");
        fs::write(self.dir.join("gp247.json"), self.manifest.to_string()).expect("write manifest");
        self.dir
    }

    /// Builds, then returns a signed copy (the key is trusted).
    pub async fn signed(self) -> PathBuf {
        signed_copy(&self.build()).await
    }

    /// Builds, signs and stages the package (the administrator has not approved anything yet).
    pub async fn stage(self) -> LifecycleResult<Staged> {
        let package = self.signed().await;
        lifecycle()
            .await
            .stage(PackageSource::Directory(package), &Actor::cli())
            .await
    }

    /// Builds, signs, stages and approves the package, so it runs.
    pub async fn install(self) -> Staged {
        let package = self.signed().await;
        activate(&package).await.expect("install the package")
    }
}

/// Signs `package` again after a test changed it with a newly trusted key.
pub async fn sign_again(package: &Path) {
    resign(package).await;
}

/// The running lifecycle service.
pub async fn service() -> laravel::container::Inject<ExtensionLifecycle> {
    lifecycle().await
}

/// Codes of a refusal; panics on success or on an infrastructure failure.
pub fn refusal_codes<T: std::fmt::Debug>(result: &LifecycleResult<T>) -> Vec<ProblemCode> {
    match result {
        Err(LifecycleError::Refused(problems)) => problems.iter().map(|p| p.code).collect(),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Zips directory `dir` (forward-slash names) into `<dir>.zip`.
pub fn zip_dir(dir: &Path) -> PathBuf {
    let target = dir.with_extension("zip");
    let mut writer = zip::ZipWriter::new(fs::File::create(&target).expect("create zip"));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    add_to_zip(&mut writer, dir, "", options);
    writer.finish().expect("finish zip");
    target
}

fn add_to_zip(writer: &mut zip::ZipWriter<fs::File>, dir: &Path, prefix: &str, options: zip::write::SimpleFileOptions) {
    let mut entries: Vec<_> = fs::read_dir(dir).expect("read directory").flatten().collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.file_type().expect("file type").is_dir() {
            add_to_zip(writer, &entry.path(), &format!("{name}/"), options);
        } else {
            writer.start_file(name, options).expect("start zip entry");
            writer
                .write_all(&fs::read(entry.path()).expect("read file"))
                .expect("write zip entry");
        }
    }
}

/// Zip with the raw `entries` given (name, bytes), for archives no honest packer would write.
pub fn raw_zip(entries: &[(&str, &[u8])]) -> PathBuf {
    let target = scratch_dir("gp247-test-zips").join("package.zip");
    let mut writer = zip::ZipWriter::new(fs::File::create(&target).expect("create zip"));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in entries {
        writer.start_file(*name, options).expect("start zip entry");
        writer.write_all(bytes).expect("write zip entry");
    }
    writer.finish().expect("finish zip");
    target
}

/// Creates the administrator `owner` holding the Administrator role, with the default translations.
pub async fn administrator() -> AdminUser {
    super::seed_translations().await;
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    super::grant_role(&admin, "administrator").await;
    admin
}

/// Rows of the extension log for `key`: `(action, outcome, code)`, oldest first.
pub async fn log_of(key: &str) -> Vec<(String, String, Option<String>)> {
    laravel::db::table("gp247_admin_extension_log")
        .select(["action", "outcome", "code"])
        .filter(col("key").eq(key))
        .order_by(col("id").asc())
        .get::<(String, String, Option<String>)>()
        .await
        .expect("read extension log")
}

/// Codes of every refusal in the extension log, oldest first.
pub async fn rejected_codes() -> Vec<String> {
    laravel::db::table("gp247_admin_extension_log")
        .select(["code"])
        .filter(col("outcome").eq("rejected"))
        .order_by(col("id").asc())
        .get::<(Option<String>,)>()
        .await
        .expect("read extension log")
        .into_iter()
        .filter_map(|(code,)| code)
        .collect()
}
