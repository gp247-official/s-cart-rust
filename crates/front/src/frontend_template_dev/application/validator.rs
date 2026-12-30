//! Fail-closed check of a template package before it is installed: manifest, allowed files and limits, every
//! view compiles in the sandbox, screen views read only names the data map provides, and every declared screen
//! renders with the sample context.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-template-package-format
// @aidlc-adr ADR-frontend-template-dev-theme-sandbox-engine

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gp247_core::kernel::{Currency, CurrencyCode, ExchangeRate, Locale};
use minijinja::Environment;
use minijinja::value::Value;
use serde::{Deserialize, Serialize};

use super::screen_job::{field_value, theme_value};
use super::theme_engine::{
    ALLOWED_FUNCTIONS, EngineLimits, InstalledPackage, RenderState, RenderedSlots, STATE_KEY, ThemeHost, ThemeSource,
    build_environment, render_view,
};
use crate::frontend_template_dev::domain::data_map::{DataMap, PLACED_BLOCKS_KEY};
use crate::frontend_template_dev::domain::manifest::TemplateManifest;
use crate::frontend_template_dev::domain::package_rules::{
    MAX_DEPTH, MAX_FILE_BYTES, MAX_FILES, MAX_PACKAGE_BYTES, classify,
};
use crate::frontend_template_dev::domain::screen::ScreenId;

/// Most problems reported for one package; the rest are summarized.
const MAX_PROBLEMS: usize = 50;
/// The manifest file.
const MANIFEST: &str = "gp247.json";
/// Layout every screen extends.
const LAYOUT_VIEW: &str = "layout.html";

/// A package that passed every check, with the files the installer copies.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidatedPackage {
    /// Parsed manifest.
    pub manifest: TemplateManifest,
    /// Package-relative paths (with `/`) of every file, sorted.
    pub files: Vec<String>,
    /// Total size in bytes.
    pub bytes: u64,
}

/// Problems found in a package, collected so an author can fix them all at once.
#[derive(Debug, Default)]
struct Problems(Vec<String>);

impl Problems {
    fn push(&mut self, problem: impl Into<String>) {
        self.0.push(problem.into());
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether more problems than can be reported were found (later checks stop early).
    fn is_full(&self) -> bool {
        self.0.len() > MAX_PROBLEMS
    }

    fn into_list(mut self) -> Vec<String> {
        if self.0.len() > MAX_PROBLEMS {
            let more = self.0.len() - MAX_PROBLEMS;
            self.0.truncate(MAX_PROBLEMS);
            self.0.push(format!("... and {more} more problems"));
        }
        self.0
    }
}

/// Checks the package in directory `dir` and returns it when installable; otherwise every problem found.
///
/// Runs on the calling thread and may take a while (every view compiles, every declared screen renders). A package the
/// product does not ship is checked in a sandbox process only ([`super::installer::check_package`]).
///
/// # Errors
///
/// The list of problems: unreadable or invalid manifest, files outside the allowlist, symbolic links, limits
/// exceeded, views that do not compile, names a screen view reads that the data map does not provide, declared
/// screens or blocks that are missing or fail to render.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn validate_package(
    dir: &Path,
    host: Arc<dyn ThemeHost>,
    limits: &EngineLimits,
) -> Result<ValidatedPackage, Vec<String>> {
    let mut problems = Problems::default();
    let (files, bytes) = list_package_files(dir)?;
    let manifest = read_manifest(dir, &files, &mut problems);
    let Some(manifest) = manifest.filter(|_| problems.is_empty()) else {
        return Err(problems.into_list());
    };
    let Some(package) = InstalledPackage::from_manifest(&manifest, dir.to_path_buf()) else {
        return Err(vec![format!("{MANIFEST}: version is invalid")]);
    };
    let sources: Arc<[ThemeSource]> = Arc::from([ThemeSource::Package(package.clone()), ThemeSource::Base]);
    let env = build_environment(sources, limits, host);
    let views: Vec<&str> = files.iter().filter_map(|file| file.strip_prefix("views/")).collect();
    check_views(&env, &views, &mut problems);
    check_declarations(&manifest, &views, &mut problems);
    if problems.is_empty() {
        dry_run(&env, &views, &package, limits, &mut problems);
    }
    if problems.is_empty() {
        Ok(ValidatedPackage { manifest, files, bytes })
    } else {
        Err(problems.into_list())
    }
}

/// Every regular file of the package in `dir` (relative, `/`-separated, sorted) and the total size, when the
/// directory holds only allowed files within the limits.
///
/// # Errors
///
/// Every problem found (with package-relative paths only): not a directory, symbolic links, files outside the
/// allowlist, exceeded limits.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn list_package_files(dir: &Path) -> Result<(Vec<String>, u64), Vec<String>> {
    if !std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir()) {
        return Err(vec!["the package is not a directory".to_string()]);
    }
    let mut problems = Problems::default();
    let listed = list_files(dir, &mut problems);
    if problems.is_empty() {
        Ok(listed)
    } else {
        Err(problems.into_list())
    }
}

/// Every regular file under `dir` (relative, `/`-separated, sorted) and the total size; reports symbolic links,
/// files outside the allowlist and exceeded limits, stopping early once the file limit or the problem limit is
/// passed.
fn list_files(dir: &Path, problems: &mut Problems) -> (Vec<String>, u64) {
    let mut files = Vec::new();
    let mut total: u64 = 0;
    let mut pending: Vec<(PathBuf, String, usize)> = vec![(dir.to_path_buf(), String::new(), 0)];
    while let Some((path, prefix, depth)) = pending.pop() {
        let entries = match std::fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(_) => {
                problems.push(format!("{prefix}: cannot be read"));
                continue;
            }
        };
        for entry in entries.flatten() {
            if files.len() > MAX_FILES || problems.is_full() {
                break;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            match classify_entry(&entry.path(), &relative, depth) {
                Ok(Entry::Directory) => pending.push((entry.path(), relative, depth + 1)),
                Ok(Entry::File(len)) => {
                    total = total.saturating_add(len);
                    files.push(relative);
                }
                Err(problem) => problems.push(problem),
            }
        }
        if files.len() > MAX_FILES {
            problems.push(format!("more than {MAX_FILES} files"));
            break;
        }
        if problems.is_full() {
            break;
        }
    }
    if total > MAX_PACKAGE_BYTES {
        problems.push(format!("package larger than {MAX_PACKAGE_BYTES} bytes"));
    }
    files.sort();
    (files, total)
}

/// What a directory entry of a package is.
enum Entry {
    /// A directory to walk.
    Directory,
    /// An allowed file of this size.
    File(u64),
}

/// Classifies the entry at `path` (package-relative `relative`, at `depth`), or says why it is not allowed.
fn classify_entry(path: &Path, relative: &str, depth: usize) -> Result<Entry, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| format!("{relative}: cannot be read"))?;
    if meta.file_type().is_symlink() {
        Err(format!("{relative}: symbolic links are not allowed"))
    } else if meta.is_dir() {
        if depth + 1 >= MAX_DEPTH {
            Err(format!("{relative}: nested deeper than {MAX_DEPTH} levels"))
        } else {
            Ok(Entry::Directory)
        }
    } else if classify(relative).is_none() {
        Err(format!(
            "{relative}: file type or name not allowed in a template package"
        ))
    } else if meta.len() > MAX_FILE_BYTES {
        Err(format!("{relative}: larger than {MAX_FILE_BYTES} bytes"))
    } else {
        Ok(Entry::File(meta.len()))
    }
}

/// The manifest, when present, readable and valid.
fn read_manifest(dir: &Path, files: &[String], problems: &mut Problems) -> Option<TemplateManifest> {
    if !files.iter().any(|file| file == MANIFEST) {
        problems.push(format!("{MANIFEST} is missing"));
        return None;
    }
    let bytes = match std::fs::read(dir.join(MANIFEST)) {
        Ok(bytes) => bytes,
        Err(_) => {
            problems.push(format!("{MANIFEST}: cannot be read"));
            return None;
        }
    };
    match TemplateManifest::parse(&bytes) {
        Ok(manifest) => {
            for problem in manifest.problems(DataMap::embedded().version) {
                problems.push(format!("{MANIFEST}: {problem}"));
            }
            Some(manifest)
        }
        Err(error) => {
            problems.push(format!("{MANIFEST}: {error}"));
            None
        }
    }
}

/// Every view compiles; screen views and the layout read only known names.
fn check_views(env: &Environment<'static>, views: &[&str], problems: &mut Problems) {
    let layout_names = all_screen_names();
    for view in views {
        let template = match env.get_template(view) {
            Ok(template) => template,
            Err(error) => {
                problems.push(format!("views/{view}: {}", describe(&error)));
                continue;
            }
        };
        let allowed = match ScreenId::from_view(view) {
            Some(screen) => DataMap::embedded().known_names(Some(screen)),
            None if *view == LAYOUT_VIEW => layout_names.clone(),
            // WHY: partials see the variables of whoever includes them (loop variables included), so a name
            // check would refuse valid files; the compile check above and the dry run cover them.
            None => continue,
        };
        let unknown: Vec<String> = template
            .undeclared_variables(false)
            .into_iter()
            .filter(|name| !allowed.contains(name.as_str()) && !ALLOWED_FUNCTIONS.contains(&name.as_str()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if !unknown.is_empty() {
            problems.push(format!(
                "views/{view}: reads names the data map does not provide: {}",
                unknown.join(", ")
            ));
        }
    }
}

/// Names any screen may provide (the layout renders around every screen).
fn all_screen_names() -> BTreeSet<&'static str> {
    let map = DataMap::embedded();
    ScreenId::ALL
        .iter()
        .flat_map(|screen| map.known_names(Some(*screen)))
        .collect()
}

/// Declared screens and blocks exist as views, and screens are screens the data map knows.
fn check_declarations(manifest: &TemplateManifest, views: &[&str], problems: &mut Problems) {
    let Some(jinja) = &manifest.jinja else { return };
    for screen in &jinja.screens {
        let view = format!("{screen}.html");
        if ScreenId::from_view(&view).is_none() {
            problems.push(format!("{MANIFEST}: `{screen}` is not a screen of the data map"));
        } else if !views.contains(&view.as_str()) {
            problems.push(format!("{MANIFEST}: screen `{screen}` has no file views/{view}"));
        }
    }
    for block in &jinja.blocks {
        let view = format!("blocks/{block}.html");
        if !views.contains(&view.as_str()) {
            problems.push(format!("{MANIFEST}: block `{block}` has no file views/{view}"));
        }
    }
}

/// Renders every screen view of the package (declared or not, since the storefront serves them all) with the
/// sample context of the data map, and every block view with the sample `block_data`.
fn dry_run(
    env: &Environment<'static>,
    views: &[&str],
    package: &InstalledPackage,
    limits: &EngineLimits,
    problems: &mut Problems,
) {
    let state = Value::from_object(RenderState {
        locale: Locale::fallback(),
        csrf_token: Some("dry-run".to_string()),
        currency: sample_currency(),
        package: Some(package.clone()),
        plugin: None,
        dry_run: true,
    });
    let theme = theme_value(Some(package));
    for view in views {
        let fixture = match (ScreenId::from_view(view), view.starts_with("blocks/")) {
            (Some(screen), _) => DataMap::embedded().fixture(screen),
            (None, true) => block_fixture(),
            (None, false) => continue,
        };
        let mut map: BTreeMap<String, Value> = match fixture {
            serde_json::Value::Object(object) => object
                .iter()
                .map(|(key, value)| (key.clone(), field_value(key, value)))
                .collect(),
            _ => BTreeMap::new(),
        };
        map.insert("theme".into(), theme.clone());
        map.insert("blocks".into(), Value::from_object(RenderedSlots::default()));
        map.insert("hooks".into(), Value::from_object(RenderedSlots::default()));
        map.insert(PLACED_BLOCKS_KEY.into(), Value::from(Vec::<String>::new()));
        map.insert(STATE_KEY.into(), state.clone());
        if let Err(error) = render_view(env, view, &Value::from(map), limits.max_output_bytes) {
            problems.push(format!("views/{view}: sample render failed: {error}"));
        }
    }
}

/// Sample context of a block view: the common variables of the home screen and an empty `block_data`.
fn block_fixture() -> serde_json::Value {
    let map = DataMap::embedded();
    let mut fixture = map.fixture(ScreenId::Home);
    if let serde_json::Value::Object(object) = &mut fixture {
        let common: BTreeSet<&str> = map.common.iter().map(|var| var.name.as_str()).collect();
        object.retain(|key, _| common.contains(key.as_str()));
        object.insert("block_data".into(), serde_json::json!({}));
    }
    fixture
}

/// Display currency of the dry run.
fn sample_currency() -> Option<Currency> {
    Some(Currency {
        code: CurrencyCode::parse("USD").ok()?,
        name: "US Dollar".into(),
        symbol: "$".into(),
        precision: 2,
        symbol_first: true,
        thousands: ",".into(),
        exchange_rate: ExchangeRate::one(),
        is_base: true,
    })
}

/// Error text with the engine's own detail (line and source excerpt).
fn describe(error: &minijinja::Error) -> String {
    let mut text = error.to_string();
    if let Some(detail) = error.detail().filter(|detail| !text.contains(detail)) {
        text.push_str(": ");
        text.push_str(detail);
    }
    text
}

#[cfg(test)]
#[path = "validator_tests.rs"]
mod tests;
