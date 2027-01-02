//! Feature-Test (app level): S-Cart ships the GP247Front template — a new shop shows it without installing anything,
//! the very same folder is a valid template package that the extension manager accepts, and every broken variant of
//! it is refused without leaving anything behind (MC-extension-model-viability).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-009
// @aidlc-story US-CLI-doctor-raw-output-scan
// @aidlc-story US-PLG-first-party-japanese-locale
// @aidlc-story US-TPL-template-vendor-resident
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-frontend-template-dev-bundled-default-template
// @aidlc-adr ADR-plugin-manager-bundled-package-conformance

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gp247_core::compat_foundation::infrastructure::translations::seed_languages;
use gp247_core::plugin_manager::application::catalog::catalog;
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::{
    activate, copy_dir, install_and_activate, lifecycle, resign, scratch_dir, signed_copy,
};
use gp247_front::frontend_template_dev::ThemeEngine;
use gp247_front::frontend_template_dev::application::installer::check_package;
use laravel::db;
use laravel::testing::prelude::*;

/// The application with storages of its own.
fn create_app() -> Application {
    let storage = scratch_dir("gp247-app-gp247front");
    app::testing::configure()
        .with_env(
            "GP247_THEME_STORAGE",
            storage.join("templates").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_PLUGIN_STORAGE",
            storage.join("plugins").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_EXTENSION_STAGING",
            storage.join(".staging").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_SEO_SITEMAP_STORAGE",
            storage.join("sitemaps").to_string_lossy().into_owned(),
        )
        .create()
}

/// The GP247Front folder of the repository.
fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("templates/GP247Front")
}

/// Root store in English with USD.
async fn store_ready() {
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template)
         VALUES ('1', 'root', 'localhost', 'en', 'USD', 1, '')
         ON CONFLICT (id) DO UPDATE SET language = 'en', currency = 'USD', template = ''"
    )
    .insert()
    .await
    .expect("root store");
    db::query!("UPDATE gp247_admin_language SET status = 0")
        .update()
        .await
        .expect("languages");
    db::query!(
        "INSERT INTO gp247_admin_language (name, code, status, sort)
         SELECT 'English', 'en', 1, 0 WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language WHERE code = 'en')"
    )
    .insert()
    .await
    .expect("english");
    db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code = 'en'")
        .update()
        .await
        .expect("english on");
}

/// A new shop shows GP247Front without installing anything, and the extension screen lists it as shipped.
#[laravel::test(app = create_app)]
async fn a_new_shop_shows_gp247front_without_installing_it(app: Application) {
    assert_test_database().await;
    store_ready().await;
    let home = app.get("/").await;
    home.assert_ok()
        .assert_see(r#"data-testid="gp247front-brand""#)
        .assert_see("/theme-assets/GP247Front/1.1.1/css/gp247front.css");
    app.get("/theme-assets/GP247Front/1.1.1/css/gp247front.css")
        .await
        .assert_ok();
    let entries = catalog(lifecycle().await.active(), Some(ExtensionGroup::Templates))
        .await
        .expect("catalog");
    let front = entries.iter().find(|e| e.key == "GP247Front").expect("listed");
    assert!(front.enabled && !front.manageable);
}

/// The sort box of the product list carries a readable label, never the name of a translation key.
#[laravel::test(app = create_app)]
async fn the_sort_box_of_gp247front_has_a_readable_label(app: Application) {
    assert_test_database().await;
    seed_languages().await.expect("translations");
    store_ready().await;
    app.get("/product")
        .await
        .assert_ok()
        .assert_see_html("<option value=\"\">Sort</option>")
        .assert_dont_see_html(">filter_sort");
}

/// GP247Front passes the package check: every screen of the data map renders with sample data, inside its layout.
#[laravel::test(app = create_app)]
async fn gp247front_renders_every_screen_of_the_data_map(_app: Application) {
    assert_test_database().await;
    let engine = laravel::resolve::<ThemeEngine>().await.expect("engine");
    let checked = check_package(&engine, &source())
        .await
        .expect("GP247Front is a valid package");
    assert_eq!(checked.manifest.config_key, "GP247Front");
    assert!(checked.files.iter().any(|file| file == "public/css/gp247front.css"));
}

/// The GP247Front folder, signed by a trusted publisher, installs through the extension manager like an upload.
#[laravel::test(app = create_app)]
async fn the_gp247front_folder_installs_as_a_signed_package(_app: Application) {
    assert_test_database().await;
    let staged = install_and_activate(&source()).await.expect("installed");
    assert_eq!(
        (staged.key.as_str(), staged.group),
        ("GP247Front", ExtensionGroup::Templates)
    );
}

/// A copy of GP247Front changed by `change`, signed again unless `sign` is false.
async fn broken(change: impl FnOnce(&Path), sign: bool) -> PathBuf {
    let package = signed_copy(&source()).await;
    change(&package);
    if sign {
        resign(&package).await;
    }
    package
}

/// Every broken variant of GP247Front is refused with its reason, and nothing is staged or installed.
#[laravel::test(app = create_app)]
async fn every_broken_variant_of_gp247front_is_refused(_app: Application) {
    assert_test_database().await;
    let big = vec![b'a'; 2 * 1024 * 1024 + 1];
    let variants: Vec<(&str, PathBuf)> = vec![
        (
            "code file",
            broken(
                |p| std::fs::write(p.join("views/run.php"), "<?php echo 1;").unwrap(),
                true,
            )
            .await,
        ),
        (
            "unknown extension",
            broken(|p| std::fs::write(p.join("public/tool.exe"), "MZ").unwrap(), true).await,
        ),
        (
            "unknown variable",
            broken(
                |p| {
                    std::fs::write(
                        p.join("views/screen/home.html"),
                        "{% extends \"layout.html\" %}{% block main %}{{ server_secret }}{% endblock %}",
                    )
                    .unwrap()
                },
                true,
            )
            .await,
        ),
        (
            "unsafe filter",
            broken(
                |p| {
                    std::fs::write(
                        p.join("views/screen/home.html"),
                        "{% extends \"layout.html\" %}{% block main %}{{ store.name|safe }}{% endblock %}",
                    )
                    .unwrap()
                },
                true,
            )
            .await,
        ),
        (
            "unsupported data map",
            broken(
                |p| {
                    let path = p.join("gp247.json");
                    let text = std::fs::read_to_string(&path)
                        .unwrap()
                        .replace("\"dataMap\": \"1\"", "\"dataMap\": \"9\"");
                    std::fs::write(path, text).unwrap();
                },
                true,
            )
            .await,
        ),
        (
            "file too large",
            broken(|p| std::fs::write(p.join("public/css/huge.css"), &big).unwrap(), true).await,
        ),
        (
            "changed after signing",
            broken(
                |p| std::fs::write(p.join("views/layout.html"), "tampered").unwrap(),
                false,
            )
            .await,
        ),
        ("unsigned", {
            let package = scratch_dir("gp247-unsigned").join("package");
            copy_dir(&source(), &package);
            package
        }),
    ];
    let total = variants.len();
    let mut refused = 0;
    for (what, package) in variants {
        let result = activate(&package).await;
        assert!(result.is_err(), "{what}: accepted");
        let code = result.err().and_then(|error| error.code());
        assert!(code.is_some(), "{what}: refused without a reason");
        refused += 1;
    }
    assert_eq!(refused, total);
    let rows = db::query!("SELECT COUNT(*) FROM gp247_admin_extension WHERE key = 'GP247Front'")
        .scalar::<i64>()
        .await
        .expect("count")
        .unwrap_or_default();
    assert_eq!(rows, 0, "nothing staged or installed");
    let _ = ProblemCode::ChecksumMismatch;
}

/// Files below `dir` whose name ends with `ending`.
fn files_below(dir: &Path, ending: &str, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_below(&path, ending, found);
        } else if path.to_string_lossy().ends_with(ending) {
            found.push(path);
        }
    }
}

/// Everything S-Cart ships says its texts in English, Vietnamese and Japanese, the options of its templates too.
#[test]
fn what_is_shipped_has_every_text_in_three_languages() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for part in ["crates", "extensions"] {
        files_below(&root.join(part), "languages.json", &mut files);
    }
    files.retain(|file| file.parent().is_some_and(|dir| dir.ends_with("resources/seed")));
    let mut texts: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for file in &files {
        let content = std::fs::read_to_string(file).expect("texts");
        // The list of languages has another shape.
        let Ok(rows) = serde_json::from_str::<Vec<[String; 4]>>(&content) else {
            continue;
        };
        for [code, text, _, language] in rows {
            assert!(!text.trim().is_empty(), "{code} is empty in {language}");
            texts.entry(code).or_default().insert(language);
        }
    }
    assert!(texts.len() > 3_000, "{} texts", texts.len());
    let mut manifests = Vec::new();
    files_below(&root.join("templates"), "gp247.json", &mut manifests);
    for manifest in &manifests {
        let manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(manifest).expect("manifest")).expect("JSON");
        for option in manifest["jinja"]["options"].as_array().into_iter().flatten() {
            let label = option["label"].as_str().expect("a label");
            texts.entry(label.to_string()).or_default();
        }
    }
    let missing: Vec<String> = texts
        .iter()
        .filter(|(_, languages)| ["en", "vi", "ja"].iter().any(|language| !languages.contains(*language)))
        .map(|(code, languages)| format!("{code}: only {languages:?}"))
        .collect();
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}
