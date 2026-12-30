//! The template kind (P0) the front crate gives the plugin manager: a template package is checked by the same
//! sandboxed validator as the B6 installer, versions live in the theme storage, and a template in use (default
//! template, or chosen by a store) cannot be turned off or removed.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-PLG-001
// @aidlc-adr ADR-plugin-manager-extension-tier-model
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gp247_core::plugin_manager::application::intake::list_files;
use gp247_core::plugin_manager::application::kinds::{ExtensionKind, KindFuture, declare_kind};
use gp247_core::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use gp247_core::plugin_manager::domain::manifest::Manifest;
use gp247_core::plugin_manager::domain::markup::scan_template;
use gp247_core::plugin_manager::domain::package_paths::is_script;
use gp247_core::plugin_manager::domain::permissions::{LANG, SCRIPTS, Usage, check_declared};
use gp247_core::plugin_manager::domain::presence::Action;
use gp247_core::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use laravel::config::Config;
use laravel::db::{self, col};

use crate::frontend_template_dev::application::bundled_template::declared_templates;
use crate::frontend_template_dev::application::installer::{InstallError, check_package};
use crate::frontend_template_dev::application::render::ThemeEngine;
use crate::frontend_template_dev::domain::package_rules::{PackageFile, classify};

/// Table holding the template each store uses.
const STORE_TABLE: &str = "gp247_admin_store";

/// The P0 kind: template packages stored under the theme storage.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone)]
pub struct TemplateKind {
    storage: PathBuf,
    default_key: String,
}

impl TemplateKind {
    /// A kind storing versions under `storage`; `default_key` is the template that can never be turned off.
    pub fn new(storage: impl Into<PathBuf>, default_key: impl Into<String>) -> Self {
        Self {
            storage: storage.into(),
            default_key: default_key.into(),
        }
    }
}

impl ExtensionKind for TemplateKind {
    fn group(&self) -> ExtensionGroup {
        ExtensionGroup::Templates
    }

    fn tier(&self) -> Tier {
        Tier::Template
    }

    fn storage(&self) -> &Path {
        &self.storage
    }

    fn check<'a>(
        &'a self,
        staging: &'a Path,
        manifest: &'a Manifest,
    ) -> KindFuture<'a, Result<(), Vec<PackageProblem>>> {
        Box::pin(async move { check_template(staging, manifest).await })
    }

    fn block_reason<'a>(&'a self, key: &'a str, action: Action) -> KindFuture<'a, Option<PackageProblem>> {
        Box::pin(async move {
            if !matches!(action, Action::Disable | Action::Uninstall) {
                return None;
            }
            if key == self.default_key {
                // WHY it may go when the build brings one of its own: storefronts fall back to that, and a bad version, or one
                // signed with a key revoked since, must not stay for ever.
                let brought = declared_templates(&laravel::config())
                    .iter()
                    .any(|template| template.manifest().is_ok_and(|manifest| manifest.config_key == key));
                return (action != Action::Uninstall || !brought)
                    .then(|| PackageProblem::new(ProblemCode::ExtensionProtected, key));
            }
            match stores_using(key).await {
                Ok(stores) if stores.is_empty() => None,
                Ok(stores) => Some(PackageProblem::new(ProblemCode::TemplateInUse, stores.join(","))),
                Err(error) => {
                    // WHY fail-closed: without the store list we cannot tell whether a storefront would break.
                    tracing::warn!(%error, template = key, "stores using the template unavailable; action refused");
                    Some(PackageProblem::new(ProblemCode::ActionNotAllowed, key))
                }
            }
        })
    }
}

/// Checks a staged template: the sandboxed package validator of the front crate, then the permissions the
/// package needs (`storefront.scripts` when it ships scripts or writes them in a view).
///
/// # Errors
///
/// `invalid_layout` with every validator problem, `permission_undeclared`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn check_template(staging: &Path, manifest: &Manifest) -> Result<(), Vec<PackageProblem>> {
    let engine = laravel::resolve::<ThemeEngine>().await.map_err(|error| {
        tracing::error!(%error, "theme engine unavailable; template package refused");
        vec![PackageProblem::new(
            ProblemCode::InvalidLayout,
            "template engine unavailable",
        )]
    })?;
    match check_package(&engine, staging).await {
        Ok(_) => {}
        Err(InstallError::Invalid(problems)) => {
            return Err(problems
                .into_iter()
                .map(|problem| PackageProblem::new(ProblemCode::InvalidLayout, problem))
                .collect());
        }
        Err(error) => return Err(vec![PackageProblem::new(ProblemCode::InvalidLayout, error.to_string())]),
    }
    let files = list_files(staging)
        .map_err(|error| vec![PackageProblem::new(ProblemCode::InvalidLayout, error.to_string())])?;
    // WHY not required: templates could ship `lang/` before anything read it; without the permission it stays unread.
    let lang =
        manifest.permissions.contains(LANG) && files.iter().any(|file| classify(file) == Some(PackageFile::Lang));
    let root = staging.to_path_buf();
    let scripts = laravel::task::spawn_blocking(move || first_script(&root, &files))
        .await
        .map_err(|error| vec![PackageProblem::new(ProblemCode::InvalidLayout, error.to_string())])??;
    if let Some(found) = scripts.as_deref().filter(|_| !manifest.permissions.contains(SCRIPTS)) {
        return Err(vec![PackageProblem::new(
            ProblemCode::PermissionUndeclared,
            format!("{SCRIPTS}: {found}"),
        )]);
    }
    let usage = Usage {
        scripts: scripts.is_some(),
        lang,
        ..Usage::default()
    };
    let (missing, unused) = check_declared(&manifest.permissions, usage);
    for warning in unused {
        tracing::info!(template = %manifest.key, %warning, "declared permission not used");
    }
    if missing.is_empty() { Ok(()) } else { Err(missing) }
}

/// Where the package first brings script to the shopper's browser: a script file, or a view that runs some. `None`
/// when nothing does. Script inside an SVG image does not count: images never run it, and the asset route serves
/// SVG sandboxed.
///
/// # Errors
///
/// `invalid_layout` for a view that cannot be read.
// @aidlc-adr ADR-plugin-manager-template-inline-script-permission
fn first_script(root: &Path, files: &[String]) -> Result<Option<String>, Vec<PackageProblem>> {
    if let Some(file) = files.iter().find(|file| is_script(file)) {
        return Ok(Some(file.clone()));
    }
    for file in files.iter().filter(|file| classify(file) == Some(PackageFile::View)) {
        let source = std::fs::read_to_string(root.join(file)).map_err(|_| {
            vec![PackageProblem::new(
                ProblemCode::InvalidLayout,
                format!("{file}: not UTF-8 text"),
            )]
        })?;
        if let Some(why) = scan_template(&source).into_iter().next() {
            return Ok(Some(format!("{file} ({why})")));
        }
    }
    Ok(None)
}

/// Stores whose template is `key`.
async fn stores_using(key: &str) -> laravel::Result<Vec<String>> {
    db::table(STORE_TABLE)
        .filter(col("template").eq(key))
        .pluck::<String>("id")
        .await
}

/// Declares the template kind to the plugin manager (front provider's `config` hook).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn declare(config: &mut Config, storage: PathBuf, default_key: String) {
    declare_kind(config, Arc::new(TemplateKind::new(storage, default_key)));
}
