//! Feature-Test: the default template ships inside the binary — a new site shows it without installing anything,
//! an owner can still install a newer version that replaces it, its assets are served like any package's, and a
//! broken shipped template stops the start instead of breaking pages.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-template-vendor-resident
// @aidlc-story US-TPL-009
// @aidlc-adr ADR-frontend-template-dev-bundled-default-template

mod support;

use std::path::Path;

use gp247_core::plugin_manager::application::catalog::catalog;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::lifecycle;
use gp247_front::frontend_template_dev::application::bundled_template::{BundledTemplate, declare_bundled_template};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;

/// Files of fixture template `name` with the manifest version set to `version` (and `view` replaced, when given),
/// leaked as the `'static` list a build script would generate.
fn shipped_files(name: &str, version: &str, view: Option<(&str, &str)>) -> &'static [(&'static str, &'static [u8])] {
    let root = support::fixture(name);
    let mut files = Vec::new();
    collect(&root, &root, &mut files);
    for (path, bytes) in &mut files {
        if path == "gp247.json" {
            let mut manifest: serde_json::Value = serde_json::from_slice(bytes).expect("manifest");
            manifest["version"] = version.into();
            *bytes = serde_json::to_vec(&manifest).expect("manifest");
        }
        if let Some((name, text)) = view
            && path == name
        {
            *bytes = text.as_bytes().to_vec();
        }
    }
    let leaked: Vec<(&'static str, &'static [u8])> = files
        .into_iter()
        .map(|(path, bytes)| {
            (
                &*Box::leak(path.into_boxed_str()),
                &*Box::leak(bytes.into_boxed_slice()),
            )
        })
        .collect();
    Box::leak(leaked.into_boxed_slice())
}

/// Every file under `dir`, relative to `root` with `/`.
fn collect(root: &Path, dir: &Path, files: &mut Vec<(String, Vec<u8>)>) {
    for entry in std::fs::read_dir(dir).expect("fixture").flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, files);
        } else {
            let relative = path
                .strip_prefix(root)
                .expect("inside")
                .to_string_lossy()
                .replace('\\', "/");
            files.push((relative, std::fs::read(&path).expect("read")));
        }
    }
}

/// The application ships the `Mini` fixture template at a version.
struct ShipsMini(&'static [(&'static str, &'static [u8])]);

impl ServiceProvider for ShipsMini {
    fn config(&self, config: &mut Config, _env: &Env) {
        declare_bundled_template(
            config,
            BundledTemplate {
                files: self.0,
                source_dir: None,
            },
        );
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// Front test application shipping `Mini` at `version`, with `Mini` as the default template.
fn shipping(version: &str, view: Option<(&str, &str)>) -> Application {
    let files = shipped_files("mini", version, view);
    support::configure()
        .with_env("GP247_THEME_DEFAULT", "Mini")
        .with_providers(|providers| {
            providers.add(ShipsMini(files));
        })
        .create()
}

fn shipping_old() -> Application {
    shipping("0.9", None)
}

fn shipping_new() -> Application {
    shipping("1.5", None)
}

fn shipping_broken() -> Application {
    shipping(
        "1.0",
        Some((
            "views/screen/home.html",
            "{% block main %}{{ nope|no_such_filter }}{% endblock %}",
        )),
    )
}

/// A new site shows the shipped default template without installing anything, and lists it as running.
#[laravel::test(app = shipping_new)]
async fn a_new_site_shows_the_shipped_template_without_installing_it(app: Application) {
    assert_test_database().await;
    app.boot().await.expect("boot");
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"<h1 class="mini-home">"#);
    let entries = catalog(lifecycle().await.active(), Some(ExtensionGroup::Templates))
        .await
        .expect("catalog");
    let mini = entries.iter().find(|e| e.key == "Mini").expect("listed");
    assert_eq!(mini.active_version.as_deref(), Some("1.5"));
    assert!(mini.enabled && !mini.manageable, "always running, nothing to turn off");
}

/// An owner installs a newer version of the default template: it replaces the shipped one at once.
#[laravel::test(app = shipping_old)]
async fn an_installed_newer_version_replaces_the_shipped_template(app: Application) {
    assert_test_database().await;
    app.boot().await.expect("boot");
    let before = app.get("/__theme/F01").await;
    before.assert_ok().assert_see("/theme-assets/Mini/0.9/");
    support::install("mini").await.expect("install mini 1.0");
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see("/theme-assets/Mini/1.0/");
}

/// The shipped template's assets are served like any package's, with a long cache.
#[laravel::test(app = shipping_new)]
async fn the_shipped_template_assets_are_served_with_a_long_cache(app: Application) {
    assert_test_database().await;
    app.boot().await.expect("boot");
    let page = app.get("/__theme/F01").await.text();
    let start = page
        .find("/theme-assets/Mini/1.5/css/mini.css?id=")
        .expect("a stylesheet marked with its contents");
    let address = page[start..].split('"').next().expect("the address");
    let response = app.get(address).await;
    response.assert_ok();
    assert!(
        response
            .headers()
            .get("cache-control")
            .is_some_and(|value| value.to_str().is_ok_and(|v| v.contains("immutable")))
    );
    app.get("/theme-assets/Mini/1.5/../gp247.json").await.assert_not_found();
}

/// A shipped template that fails the package check does not stop the start (commands keep working); it is not
/// served — the base screens stand in — and `gp247:doctor` reports it.
#[laravel::test(app = shipping_broken)]
async fn a_broken_shipped_template_is_not_served_and_the_doctor_reports_it(app: Application) {
    assert_test_database().await;
    app.boot()
        .await
        .expect("the start does not depend on the shipped template");
    let page = app.get("/__theme/F01").await;
    page.assert_ok();
    assert!(!page.text().contains("mini-home"), "the base screens stand in");
    let engine = laravel::resolve::<gp247_front::frontend_template_dev::ThemeEngine>()
        .await
        .expect("engine");
    assert!(!engine.bundled_problems().await.is_empty());
    let report = gp247_front::frontend_template_dev::infrastructure::checks::report(1, engine.check_shipped().await);
    assert_eq!(
        report.level,
        gp247_core::system_cli::domain::health::HealthLevel::Critical
    );
}

/// Starting the application writes nothing: the shipped template is written the first time a page needs it.
#[laravel::test(app = shipping_new)]
async fn starting_the_application_writes_no_template_file(app: Application) {
    assert_test_database().await;
    app.boot().await.expect("boot");
    let engine = laravel::resolve::<gp247_front::frontend_template_dev::ThemeEngine>()
        .await
        .expect("engine");
    let bundled = engine.storage().join(".bundled");
    assert!(!bundled.exists(), "nothing written at start");
    app.get("/__theme/F01").await.assert_ok();
    assert!(bundled.exists(), "written on first use");
}
