//! The declarative plugin kind (P1): a package of data only — manifest, storefront partials, language files and
//! public assets. No code, no script outside `public/`, every surface declared and covered by a permission.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces
// @aidlc-adr ADR-plugin-manager-declared-permission-approval

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::intake::list_files;
use super::kinds::{ExtensionKind, KindFuture};
use super::sandbox::partials::compile_partials;
use super::sandbox::pool::{SandboxError, SandboxPool};
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::manifest::Manifest;
use crate::plugin_manager::domain::markup::{MarkupUse, scan_markup};
use crate::plugin_manager::domain::package_paths::{DeclarativeFile, declarative_file, is_script};
use crate::plugin_manager::domain::permissions::{EXTERNAL_ORIGINS, Usage, check_declared};
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};

/// Largest partial or language file, in bytes.
const MAX_TEXT_FILE_BYTES: u64 = 256 * 1024;

/// The P1 kind, storing versions under the plugin storage.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone)]
pub struct DeclarativeKind {
    storage: PathBuf,
}

impl DeclarativeKind {
    /// A kind storing versions under `storage`.
    pub fn new(storage: impl Into<PathBuf>) -> Self {
        Self {
            storage: storage.into(),
        }
    }
}

impl ExtensionKind for DeclarativeKind {
    fn group(&self) -> ExtensionGroup {
        ExtensionGroup::Plugins
    }

    fn tier(&self) -> Tier {
        Tier::Declarative
    }

    fn storage(&self) -> &Path {
        &self.storage
    }

    fn check<'a>(
        &'a self,
        staging: &'a Path,
        manifest: &'a Manifest,
    ) -> KindFuture<'a, Result<(), Vec<PackageProblem>>> {
        Box::pin(async move {
            let compiled = compile_results(staging).await?;
            check_declarative(staging, manifest, &compiled)
        })
    }
}

/// Checks a staged P1 package: allowed files only, partials that compile, language files that are flat string
/// maps, and permissions covering every surface used. `compiled` tells of every partial whether it compiles
/// ([`compile_results`]); one it does not know is refused.
///
/// # Errors
///
/// `file_not_allowed`, `invalid_layout` (unreadable partial or language file), `permission_undeclared`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn check_declarative(
    staging: &Path,
    manifest: &Manifest,
    compiled: &CompileResults,
) -> Result<(), Vec<PackageProblem>> {
    let files = list_files(staging)
        .map_err(|error| vec![PackageProblem::new(ProblemCode::InvalidLayout, error.to_string())])?;
    let mut problems = Vec::new();
    let mut usage = Usage {
        menu: !manifest.admin.menu.is_empty(),
        config: !manifest.admin.config.is_empty(),
        ..Usage::default()
    };
    for file in &files {
        match declarative_file(file) {
            None => problems.push(PackageProblem::new(ProblemCode::FileNotAllowed, file.as_str())),
            Some(DeclarativeFile::Meta) => {}
            Some(DeclarativeFile::Asset) => usage.scripts |= is_script(file),
            Some(DeclarativeFile::Partial) => {
                usage.blocks = true;
                match check_partial(&staging.join(file), file, compiled) {
                    Ok(found) => {
                        usage.scripts |= !found.scripts.is_empty();
                        problems.extend(undeclared_addresses(manifest, file, &found));
                    }
                    Err(problem) => problems.push(problem),
                }
            }
            Some(DeclarativeFile::Lang) => {
                usage.lang = true;
                problems.extend(check_lang(&staging.join(file), file));
            }
        }
    }
    let (missing, unused) = check_declared(&manifest.permissions, usage);
    for warning in unused {
        tracing::info!(extension = %manifest.key, %warning, "declared permission not used");
    }
    problems.extend(missing);
    if problems.is_empty() { Ok(()) } else { Err(problems) }
}

/// Reads a small UTF-8 text file of the package.
pub(super) fn read_text(path: &Path, name: &str) -> Result<String, PackageProblem> {
    let invalid = |why: &str| PackageProblem::new(ProblemCode::InvalidLayout, format!("{name}: {why}"));
    let size = fs::metadata(path).map_err(|_| invalid("unreadable"))?.len();
    if size > MAX_TEXT_FILE_BYTES {
        return Err(invalid("too large"));
    }
    fs::read_to_string(path).map_err(|_| invalid("not UTF-8 text"))
}

/// Every partial by package-relative name, with the reason when it does not compile.
pub type CompileResults = BTreeMap<String, Option<String>>;

/// Compiles the storefront partials of the package in `staging` as templates, in a sandbox process: compiling alone can use all memory or never finish.
///
/// # Errors
///
/// `invalid_layout` when the partials broke the limits of the process, or no process could check them (nothing is
/// installed unchecked).
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation
pub async fn compile_results(staging: &Path) -> Result<CompileResults, Vec<PackageProblem>> {
    let refused = |detail: String| vec![PackageProblem::new(ProblemCode::InvalidLayout, detail)];
    let partials = partial_sources(staging);
    if partials.is_empty() {
        return Ok(BTreeMap::new());
    }
    let pool = laravel::resolve::<SandboxPool>().await.map_err(|error| {
        tracing::error!(%error, "no sandbox to check the partials of a plugin; plugin refused");
        refused("the storefront partials could not be checked".to_string())
    })?;
    let mut broken = compile_partials(&pool, &partials).await.map_err(|error| {
        tracing::warn!(%error, "partials of a plugin could not be checked; plugin refused");
        refused(match error {
            SandboxError::LimitExceeded(_) => {
                "the storefront partials use too much memory or time to compile".to_string()
            }
            _ => "the storefront partials could not be checked".to_string(),
        })
    })?;
    Ok(partials
        .into_keys()
        .map(|file| {
            let reason = broken.remove(&file);
            (file, reason)
        })
        .collect())
}

/// Source of every storefront partial of the package; unreadable ones are left to [`check_declarative`] to report.
pub(super) fn partial_sources(staging: &Path) -> BTreeMap<String, String> {
    list_files(staging)
        .unwrap_or_default()
        .into_iter()
        .filter(|file| matches!(declarative_file(file), Some(DeclarativeFile::Partial)))
        .filter_map(|file| {
            let source = read_text(&staging.join(&file), &file).ok()?;
            Some((file, source))
        })
        .collect()
}

/// A storefront partial must compile as a template; what it makes the browser run or load is returned.
fn check_partial(path: &Path, name: &str, compiled: &CompileResults) -> Result<MarkupUse, PackageProblem> {
    let source = read_text(path, name)?;
    let reason = match compiled.get(name) {
        Some(None) => return Ok(scan_markup(&source)),
        Some(Some(reason)) => reason.as_str(),
        None => "could not be checked",
    };
    Err(PackageProblem::new(
        ProblemCode::InvalidLayout,
        format!("{name}: {reason}"),
    ))
}

/// External addresses of partial `name` its manifest does not declare (`storefront.external_origins`), and
/// addresses no manifest can declare.
fn undeclared_addresses(manifest: &Manifest, name: &str, found: &MarkupUse) -> Vec<PackageProblem> {
    let declared = &manifest.permissions;
    let missing = found
        .origins
        .iter()
        .filter(|origin| !declared.contains(EXTERNAL_ORIGINS) || !declared.origins().contains(origin))
        .map(|origin| format!("{EXTERNAL_ORIGINS}: {origin} ({name})"));
    let never = found
        .undeclarable
        .iter()
        .map(|address| format!("{EXTERNAL_ORIGINS}: {address} cannot be declared, only fixed https origins ({name})"));
    missing
        .chain(never)
        .map(|detail| PackageProblem::new(ProblemCode::PermissionUndeclared, detail))
        .collect()
}

/// A language file must be a JSON object of strings.
fn check_lang(path: &Path, name: &str) -> Option<PackageProblem> {
    let text = match read_text(path, name) {
        Ok(text) => text,
        Err(problem) => return Some(problem),
    };
    let flat = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v.as_object().map(|o| o.values().all(Value::is_string)))
        .unwrap_or(false);
    (!flat).then(|| {
        PackageProblem::new(
            ProblemCode::InvalidLayout,
            format!("{name}: must be a JSON object of strings"),
        )
    })
}
